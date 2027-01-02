//! `redemption --movie NAME`: pure-Rust Bink 1 playback through `tsl-movies` and `tsl-audio`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use tsl_movies::Stream;

use crate::movie_player::{Audio, Item, play_window, write_frame_png};

const USAGE: &str = "\
usage: redemption --movie NAME[,NAME...]|FILE [--game DIR] [--size WxH] [--loop] [--volume 0-100] [--mute]
                  [--screenshot OUT.png [--frame N | --time SECONDS]] [--info] [--unskippable]

Plays .bik movies from the game data's Movies folder in a window using the pure-Rust Bink 1
decoder (`tsl-movies`) and audio mixer (`tsl-audio`). Esc or a left click skips a movie unless
--unskippable is set; --loop repeats the list.

--screenshot draws frame N (--frame) or the frame at SECONDS (--time; default: first) of the
first movie into OUT.png at --size (default 1280x720) without a window or sound.";

pub(crate) const FORMAT_OFFSCREEN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Args {
    game: PathBuf,
    names: Vec<String>,
    width: u32,
    height: u32,
    screenshot: Option<PathBuf>,
    frame: Option<usize>,
    time: Option<f64>,
    looping: bool,
    volume: Option<f32>,
    mute: bool,
    info: bool,
    unskippable: bool,
}

fn parse(raw: &[String]) -> Result<Args, String> {
    let mut game = tsl_render::discover_install();
    let (mut names, mut width, mut height) = (None, 1280, 720);
    let mut args = Args { game: PathBuf::new(), names: Vec::new(), width, height, screenshot: None, frame: None, time: None, looping: false, volume: None, mute: false, info: false, unskippable: false };
    let mut it = raw.iter();
    let value = |it: &mut std::slice::Iter<String>, what: &str| it.next().cloned().ok_or(format!("{what} needs a value"));
    while let Some(a) = it.next() {
        match a.as_str() {
            "--movie" => names = Some(value(&mut it, "--movie")?),
            "--game" => game = Some(PathBuf::from(value(&mut it, "--game")?)),
            "--size" => {
                let text = value(&mut it, "--size")?;
                let (w, h) = text.split_once(['x', 'X']).ok_or("--size wants WxH")?;
                width = w.parse().map_err(|e| format!("--size: {e}"))?;
                height = h.parse().map_err(|e| format!("--size: {e}"))?;
            }
            "--screenshot" => args.screenshot = Some(PathBuf::from(value(&mut it, "--screenshot")?)),
            "--frame" => args.frame = Some(value(&mut it, "--frame")?.parse().map_err(|e| format!("--frame: {e}"))?),
            "--time" => args.time = Some(value(&mut it, "--time")?.parse().map_err(|e| format!("--time: {e}"))?),
            "--volume" => args.volume = Some(value(&mut it, "--volume")?.parse().map_err(|e| format!("--volume: {e}"))?),
            "--loop" => args.looping = true,
            "--mute" => args.mute = true,
            "--info" => args.info = true,
            "--unskippable" => args.unskippable = true,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown option {other}\n\n{USAGE}")),
        }
    }
    let list = names.ok_or(USAGE)?;
    args.names = list.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
    if args.names.is_empty() {
        return Err(USAGE.into());
    }
    args.game = game.ok_or("compatible game data not found in Steam or GOG libraries; use --game DIR or set REDEMPTION_GAME_DIR")?;
    (args.width, args.height) = (width.max(1), height.max(1));
    Ok(args)
}

pub fn main(raw: &[String]) -> Result<(), String> {
    let args = parse(raw)?;
    let first = &args.names[0];
    let path = tsl_movies::find(&args.game, first).ok_or_else(|| format!("{first}: no such movie in {}", args.game.join("Movies").display()))?;
    let stream = Stream::open(&path)?;
    let h = &stream.header;
    println!("{}: {}x{}, {} frames at {:.3} fps ({:.1} s){}", path.display(), h.width, h.height, h.frames, h.fps(), h.duration(), h.audio.first().map(|t| format!(", audio {} Hz x {}", t.sample_rate, t.channels())).unwrap_or_default());
    if args.info {
        let [x, y, w, hh] = layout((args.width, args.height), (h.width, h.height));
        println!("drawn at {x},{y}, {w}x{hh} in {}x{} (InitializeMovie's scale: the window's width over the movie's)", args.width, args.height);
    }
    if let Some(out) = args.screenshot.clone() {
        return screenshot(stream, &args, &out);
    }
    drop(stream);
    let items = args.names.iter().map(|n| Item { name: n.clone(), skippable: !args.unskippable }).collect();
    let gain = movie_gain(&args.game, args.volume);
    let audio = if args.mute { Audio::None } else { Audio::Device(gain) };
    let report = play_window(&args.game, items, audio, (args.width, args.height), args.looping)?;
    report.print();
    Ok(())
}

/// Where the game draws a movie in its window: at its own size
/// when the widths agree, else scaled by window width / movie width (a float), each side
/// truncated (cvttsd2si), centred (halved toward zero). [x, y, width, height] in pixels.
/// (With equal widths and a taller movie the game's unsigned halving goes wrong; here it
/// centres.)
pub fn layout(window: (u32, u32), movie: (u32, u32)) -> [i32; 4] {
    let (ww, wh) = (window.0 as i32, window.1 as i32);
    let (mw, mh) = (movie.0 as i32, movie.1 as i32);
    match tsl_render::movie_play::placement(ww, wh, movie) {
        tsl_render::movie_play::Placement { scale: Some((w, h)), x, y } => [x as i32, y as i32, w, h],
        tsl_render::movie_play::Placement { scale: None, .. } => [0, (wh - mh) / 2, mw, mh],
    }
}

/// The movie volume as the engine sets it: BinkSetVolume((Movie Volume << 15) / 100), 32768 the
/// file's own level; taken here as a linear gain.
pub fn movie_gain(game: &Path, volume: Option<f32>) -> f32 {
    let v = volume.or_else(|| Some(crate::movie_ini::MovieOptions::load(game).volume)).unwrap_or(100.0).clamp(0.0, 100.0);
    tsl_render::movie_play::volume_word(v as u32, 0) as f32 / 32768.0
}

const SHADER: &str = r#"
struct Rect { r: vec4<f32> };
@group(0) @binding(0) var<uniform> rect: Rect;
@group(0) @binding(1) var tex: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0));
    let c = corners[i];
    var o: Out;
    o.pos = vec4(mix(rect.r.x, rect.r.z, c.x), mix(rect.r.y, rect.r.w, c.y), 0.0, 1.0);
    o.uv = c;
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    return vec4(textureSample(tex, samp, i.uv).rgb, 1.0);
}
"#;

const YUV_SHADER: &str = r#"
struct Rect { r: vec4<f32> };
@group(0) @binding(0) var<uniform> rect: Rect;
@group(0) @binding(1) var tex_y: texture_2d<f32>;
@group(0) @binding(2) var tex_u: texture_2d<f32>;
@group(0) @binding(3) var tex_v: texture_2d<f32>;
@group(0) @binding(4) var samp: sampler;
struct Out { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> Out {
    var corners = array<vec2<f32>, 6>(vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, 1.0), vec2(1.0, 0.0), vec2(1.0, 1.0));
    let c = corners[i];
    var o: Out;
    o.pos = vec4(mix(rect.r.x, rect.r.z, c.x), mix(rect.r.y, rect.r.w, c.y), 0.0, 1.0);
    o.uv = c;
    return o;
}
@fragment fn fs(i: Out) -> @location(0) vec4<f32> {
    let y_raw = textureSample(tex_y, samp, i.uv).r;
    let u_raw = textureSample(tex_u, samp, i.uv).r;
    let v_raw = textureSample(tex_v, samp, i.uv).r;
    let y = max(y_raw - 16.0 / 255.0, 0.0) * (255.0 / 219.0);
    let u = u_raw - 128.0 / 255.0;
    let v = v_raw - 128.0 / 255.0;
    let r = clamp(y + 1.5960267857 * v, 0.0, 1.0);
    let g = clamp(y - 0.3917622901 * u - 0.8129676472 * v, 0.0, 1.0);
    let b = clamp(y + 2.0172321429 * u, 0.0, 1.0);
    return vec4(r, g, b, 1.0);
}
"#;

/// GPU-side BT.601 studio-range YUV 4:2:0 presenter: uploads raw Y, U, V `R8Unorm` planes
/// directly from decoded `tsl_movies::Frame` buffers (1.5 bytes/pixel vs 4 bytes/pixel RGBA8)
/// and performs color conversion in the fragment shader, eliminating CPU YUV->RGBA overhead.
pub(crate) struct YuvGfx {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    tex_y: wgpu::Texture,
    tex_u: wgpu::Texture,
    tex_v: wgpu::Texture,
    rect: wgpu::Buffer,
    movie: (u32, u32),
}

impl YuvGfx {
    pub(crate) fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, movie: (u32, u32)) -> YuvGfx {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("movie yuv"), source: wgpu::ShaderSource::Wgsl(YUV_SHADER.into()) });
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("movie yuv"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("movie yuv"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("movie yuv"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let plane_tex = |label: &'static str, width: u32, height: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let (cw, ch) = (movie.0.div_ceil(2), movie.1.div_ceil(2));
        let tex_y = plane_tex("movie plane Y", movie.0, movie.1);
        let tex_u = plane_tex("movie plane U", cw, ch);
        let tex_v = plane_tex("movie plane V", cw, ch);
        let rect = device.create_buffer(&wgpu::BufferDescriptor { label: Some("movie yuv rect"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let view_y = tex_y.create_view(&Default::default());
        let view_u = tex_u.create_view(&Default::default());
        let view_v = tex_v.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("movie yuv"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: rect.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view_y) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&view_u) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&view_v) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        YuvGfx { device, queue, pipeline, group, tex_y, tex_u, tex_v, rect, movie }
    }

    pub(crate) fn upload_frame(&self, frame: &tsl_movies::Frame) {
        let upload_plane = |tex: &wgpu::Texture, plane: &tsl_movies::Plane| {
            let bytes = plane.stride * plane.height;
            if bytes == 0 || plane.width == 0 || plane.height == 0 || bytes > plane.data.len() {
                return;
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                &plane.data[..bytes],
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(plane.stride as u32), rows_per_image: Some(plane.height as u32) },
                wgpu::Extent3d { width: plane.width as u32, height: plane.height as u32, depth_or_array_layers: 1 },
            );
        };
        upload_plane(&self.tex_y, frame.y());
        upload_plane(&self.tex_u, frame.u());
        upload_plane(&self.tex_v, frame.v());
    }

    pub(crate) fn draw(&self, target: &wgpu::TextureView, window: (u32, u32)) {
        let [x, y, w, h] = layout(window, self.movie);
        let (ww, wh) = (window.0.max(1) as f32, window.1.max(1) as f32);
        let ndc = [x as f32 / ww * 2.0 - 1.0, 1.0 - y as f32 / wh * 2.0, (x + w) as f32 / ww * 2.0 - 1.0, 1.0 - (y + h) as f32 / wh * 2.0];
        self.queue.write_buffer(&self.rect, 0, bytemuck::cast_slice(&ndc));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("movie yuv"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..6, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }
}

/// The frame as a texture, drawn as one quad where `layout` puts it, on black.
pub(crate) struct Gfx {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    texture: wgpu::Texture,
    rect: wgpu::Buffer,
    movie: (u32, u32),
}

impl Gfx {
    pub(crate) async fn device(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<(wgpu::Device, wgpu::Queue), String> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: surface, force_fallback_adapter: false })
            .await
            .map_err(|e| format!("no GPU adapter: {e}"))?;
        adapter
            .request_device(&wgpu::DeviceDescriptor { label: Some("redemption movie"), required_features: wgpu::Features::empty(), required_limits: wgpu::Limits::default(), memory_hints: wgpu::MemoryHints::Performance, trace: wgpu::Trace::Off })
            .await
            .map_err(|e| format!("GPU device: {e}"))
    }

    pub(crate) fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat, movie: (u32, u32)) -> Gfx {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("movie"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("movie"),
            entries: &[
                wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("movie"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("movie"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("movie frame"),
            size: wgpu::Extent3d { width: movie.0, height: movie.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let rect = device.create_buffer(&wgpu::BufferDescriptor { label: Some("movie rect"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        // BinkBuffer's stretch is DirectDraw's or GDI's; a bilinear one here.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let view = texture.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("movie"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: rect.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        Gfx { device, queue, pipeline, group, texture, rect, movie }
    }

    pub(crate) fn upload(&self, rgba: &[u8]) {
        let (w, h) = self.movie;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &self.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
    }

    pub(crate) fn draw(&self, target: &wgpu::TextureView, window: (u32, u32)) {
        let [x, y, w, h] = layout(window, self.movie);
        let (ww, wh) = (window.0.max(1) as f32, window.1.max(1) as f32);
        let ndc = [x as f32 / ww * 2.0 - 1.0, 1.0 - y as f32 / wh * 2.0, (x + w) as f32 / ww * 2.0 - 1.0, 1.0 - (y + h) as f32 / wh * 2.0];
        self.queue.write_buffer(&self.rect, 0, bytemuck::cast_slice(&ndc));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("movie"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            pass.draw(0..6, 0..1);
        }
        self.queue.submit([encoder.finish()]);
    }
}


/// The frame showing `seconds` in (frame N covers N/fps up to (N+1)/fps).
fn frame_at(header: &tsl_movies::Header, seconds: f64) -> usize {
    ((seconds.max(0.0) * header.fps()) as usize).min(header.frames as usize - 1)
}

fn screenshot(mut stream: Stream, args: &Args, out: &Path) -> Result<(), String> {
    let target_frame = args.frame.unwrap_or_else(|| frame_at(&stream.header, args.time.unwrap_or(0.0))).min(stream.header.frames as usize - 1);
    let start = Instant::now();
    for _ in 0..=target_frame {
        if let Err(e) = stream.next_frame() {
            eprintln!("frame {}: {e}", stream.position() - 1);
        }
    }
    let decode = start.elapsed().as_secs_f64();
    let mut rgba = Vec::new();
    stream.rgba(&mut rgba);
    let instance = wgpu::Instance::default();
    let (device, queue) = pollster::block_on(Gfx::device(&instance, None))?;
    let h = &stream.header;
    write_frame_png(&device, &queue, &rgba, (h.width, h.height), (args.width, args.height), out)?;
    let s = stream.video.stats;
    println!("wrote {} ({}x{}): frame {target_frame} of {} ({:.2} s in), {} frames decoded in {decode:.2} s, {} errors", out.display(), args.width, args.height, h.frames, target_frame as f64 / h.fps(), s.frames, s.errors);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::layout;

    #[test]
    fn the_game_scales_to_the_window_width_and_centres() {
        // 1600x680 in 1280x720: 0.8, 1280x544, 88 rows of black above and below.
        assert_eq!(layout((1280, 720), (1600, 680)), [0, 88, 1280, 544]);
        // A 4:3 movie in a 16:9 window: 2.0, 1280x960, its top and bottom cut.
        assert_eq!(layout((1280, 720), (640, 480)), [0, -120, 1280, 960]);
        // The same width: as it is, centred.
        assert_eq!(layout((1600, 900), (1600, 680)), [0, 110, 1600, 680]);
        // 1920x1080 in 1366x768: 1366/1920 as a float is 0.71145832538..., just under, so
        // 1920 times it truncates to 1365.
        assert_eq!(layout((1366, 768), (1920, 1080)), [0, 0, 1365, 768]);
    }

    #[test]
    fn the_volume_is_expected_fixed_point_fraction() {
        let dir = std::env::temp_dir();
        assert_eq!(super::movie_gain(&dir, Some(100.0)), 1.0);
        // (85 << 15) / 100 = 27852.
        assert_eq!(super::movie_gain(&dir, Some(85.0)), 27852.0 / 32768.0);
        assert_eq!(super::movie_gain(&dir, Some(0.0)), 0.0);
    }

    #[test]
    fn gpu_bt601_coefficients_match_cpu_yuv_table() {
        let gpu_rgb = |y_u8: u8, u_u8: u8, v_u8: u8| -> (u8, u8, u8) {
            let y = ((y_u8 as f64 / 255.0) - 16.0 / 255.0).max(0.0) * (255.0 / 219.0);
            let u = (u_u8 as f64 / 255.0) - 128.0 / 255.0;
            let v = (v_u8 as f64 / 255.0) - 128.0 / 255.0;
            let r = (y + 1.5960267857 * v).clamp(0.0, 1.0);
            let g = (y - 0.3917622901 * u - 0.8129676472 * v).clamp(0.0, 1.0);
            let b = (y + 2.0172321429 * u).clamp(0.0, 1.0);
            ((r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8)
        };
        for &(y, u, v) in &[
            (16, 128, 128),
            (235, 128, 128),
            (126, 128, 128),
            (81, 90, 240),
            (145, 54, 34),
            (41, 240, 110),
            (210, 16, 146),
            (170, 166, 16),
        ] {
            let (gr, gg, gb) = gpu_rgb(y, u, v);
            let (cr, cg, cb) = tsl_movies::yuv::rgb(y, u, v);
            assert!(
                gr.abs_diff(cr) <= 1 && gg.abs_diff(cg) <= 1 && gb.abs_diff(cb) <= 1,
                "Y={y} U={u} V={v}: gpu=({gr},{gg},{gb}) vs cpu=({cr},{cg},{cb})"
            );
        }
    }
}
