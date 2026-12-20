// `1.0 <= alpha` is false for a NaN: the negation is the game's.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

/// What a dispatcher does with a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handler {
    /// A case with code, at this address.
    Code(u32),
    Empty,
    Default,
}

/// The verdict on a mode for the standalone engine on standard GPU path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Reached, and src/shader.wgsl does it: how.
    Wgsl(&'static str),
    /// A state reset (programs and textures off): wgpu's pipelines carry no such state.
    Reset,
    Skin(&'static str),
    /// Reached in the game and not drawn here: why.
    Missing(&'static str),
    /// Reached only with NV2x-level shaders (`--gpu-class nv2x`); unit-tested plans only.
    Nv2x(&'static str),
    /// No draw path the AMD chain takes asks for it: the evidence.
    Dead(&'static str),
}

pub struct State {
    pub mode: u8,
    /// (dead on the AMD chain).
    pub gl: Handler,
    /// (the live dispatcher).
    pub arb: Handler,
    /// The ARB program globals the handler binds, when it binds any.
    pub programs: &'static [u32],
    pub callers: &'static [&'static str],
    pub reach: Reach,
}

pub const STATES: [State; 0x6e] = [
    State { mode: 0x00, gl: Handler::Code(0x42abde), arb: Handler::Code(0x4b50f3), programs: &[], callers: &["every draw path", "PartTriMesh::Draw", "internal"], reach: Reach::Reset },
    State { mode: 0x01, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["RenderFlatDecal"], reach: Reach::Dead("only RenderFlatDecal asks for it, and never returns the decal path") },
    State { mode: 0x02, gl: Handler::Empty, arb: Handler::Code(0x4b6074), programs: &[0xa7b99c], callers: &["RenderSkinnedVP", "(2)", "RenderBumpMapped (6)", "RenderNormalMapped (7)"], reach: Reach::Skin("RenderSkinnedVP (the bump skins of c_mk1_drd) and the bump paths: the skin programs belong to ren-skins; the others are not reached") },
    State { mode: 0x03, gl: Handler::Default, arb: Handler::Code(0x4b5239), programs: &[0xa7b9a0], callers: &["RenderSkinnedVP", "(2)", "RenderBumpMapped (6)", "RenderNormalMapped (7)"], reach: Reach::Skin("RenderSkinnedVP (the bump skins of c_mk1_drd) and the bump paths: the skin programs belong to ren-skins; the others are not reached") },
    State { mode: 0x04, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x05, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x06, gl: Handler::Empty, arb: Handler::Code(0x4b5291), programs: &[0xa7b98c], callers: &["RenderSkinnedVP", "(2)", "RenderBumpMapped (6)", "RenderNormalMapped (7)"], reach: Reach::Skin("RenderSkinnedVP (the bump skins of c_mk1_drd) and the bump paths: the skin programs belong to ren-skins; the others are not reached") },
    State { mode: 0x07, gl: Handler::Empty, arb: Handler::Code(0x4b54ee), programs: &[0xa7b990], callers: &["RenderSkinnedVP", "(2)", "RenderBumpMapped (6)", "RenderNormalMapped (7)"], reach: Reach::Skin("RenderSkinnedVP (the bump skins of c_mk1_drd) and the bump paths: the skin programs belong to ren-skins; the others are not reached") },
    State { mode: 0x08, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["RenderLightMappedBumpDiffuse", "RenderLightMappedBumpSpecular", "RenderNormalMapped", "RenderBumpMapped", "internal", "RenderSkinnedVP"], reach: Reach::Dead("only RenderLightMappedBump*, RenderBumpMapped, or ask for it, and never returns their paths (3, 4, 5, 2, 0x10)") },
    State { mode: 0x09, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["RenderLightMappedBumpDiffuse", "RenderLightMappedBumpSpecular", "RenderNormalMapped", "RenderBumpMapped", "internal", "RenderSkinnedVP"], reach: Reach::Dead("only RenderLightMappedBump*, RenderBumpMapped, or ask for it, and never returns their paths (3, 4, 5, 2, 0x10)") },
    State { mode: 0x0a, gl: Handler::Code(0x42b161), arb: Handler::Default, programs: &[], callers: &["RenderLightMappedBumpDiffuse", "RenderLightMappedBumpSpecular", "RenderNormalMapped", "RenderBumpMapped", "internal", "RenderSkinnedVP"], reach: Reach::Dead("only RenderLightMappedBump*, RenderBumpMapped, or ask for it, and never returns their paths (3, 4, 5, 2, 0x10)") },
    State { mode: 0x0b, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["RenderLightMappedBumpDiffuse", "RenderLightMappedBumpSpecular", "RenderNormalMapped", "RenderBumpMapped", "internal", "RenderSkinnedVP"], reach: Reach::Dead("only RenderLightMappedBump*, RenderBumpMapped, or ask for it, and never returns their paths (3, 4, 5, 2, 0x10)") },
    State { mode: 0x0c, gl: Handler::Default, arb: Handler::Default, programs: &[], callers: &["RenderLightMappedBumpDiffuse", "RenderLightMappedBumpSpecular", "RenderNormalMapped", "RenderBumpMapped", "internal", "RenderSkinnedVP"], reach: Reach::Dead("only RenderLightMappedBump*, RenderBumpMapped, or ask for it, and never returns their paths (3, 4, 5, 2, 0x10)") },
    State { mode: 0x0d, gl: Handler::Code(0x42ae7b), arb: Handler::Code(0x4b53c9), programs: &[], callers: &["RenderLightMappedBumpDiffuse", "RenderLightMappedBumpSpecular", "RenderNormalMapped", "RenderBumpMapped", "internal", "RenderSkinnedVP"], reach: Reach::Dead("only RenderLightMappedBump*, RenderBumpMapped, or ask for it, and never returns their paths (3, 4, 5, 2, 0x10)") },
    State { mode: 0x0e, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x0f, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("only asks for it (the NV1x/NV2x bump pass), unreached") },
    State { mode: 0x10, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x11, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x12, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["RenderSpecularBumpMappedPass"], reach: Reach::Dead("only RenderSpecularBumpMappedPass asks for it, unreached") },
    State { mode: 0x13, gl: Handler::Empty, arb: Handler::Code(0x4b5626), programs: &[0xa7b984], callers: &["RenderEnvironmentMapped"], reach: Reach::Wgsl("environment: tex * v0 + env * (1 - tex.a)") },
    State { mode: 0x14, gl: Handler::Default, arb: Handler::Code(0x4b57b5), programs: &[0xa7b988], callers: &["RenderEnvironmentMapped (from RenderSkinnedVP)"], reach: Reach::Skin("RenderSkinnedVP's environment-mapped skin parts: it passes RenderEnvironmentMapped's third argument 1 when AurATIValidate holds, true on the reference; RenderEnvironmentMappedVP and path 10 push 0. The program is arb_modes.wgsl fp_env_decal (ren-skin-vp-draw)") },
    State { mode: 0x15, gl: Handler::Empty, arb: Handler::Code(0x4b6096), programs: &[], callers: &["RenderNV1xEMLM"], reach: Reach::Dead("only RenderNV1xEMLM asks for it (path 9), unreached") },
    State { mode: 0x16, gl: Handler::Empty, arb: Handler::Code(0x4b5b8f), programs: &[0xa7b994], callers: &["RenderEMLM"], reach: Reach::Wgsl("environment + lightmap") },
    State { mode: 0x17, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the ARB dispatcher has no handler") },
    State { mode: 0x18, gl: Handler::Empty, arb: Handler::Code(0x4b5e4c), programs: &[0xa7b998], callers: &["internal", "RenderSkinnedVP"], reach: Reach::Skin("RenderSkinnedVP / : skin and bump programs (ren-skins); 0x1d also binds the normalization cube map") },
    State { mode: 0x19, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x1a, gl: Handler::Empty, arb: Handler::Code(0x4b5ae2), programs: &[0xa7b980], callers: &["RenderLightMapped", "internal", "internal", "RenderNV1xEMLM"], reach: Reach::Wgsl("lightmap: tex * (v0 + lightmap)") },
    State { mode: 0x1b, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x1c, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["internal", "RenderSkinnedVP"], reach: Reach::Skin("RenderSkinnedVP / : skin and bump programs (ren-skins); 0x1d also binds the normalization cube map") },
    State { mode: 0x1d, gl: Handler::Empty, arb: Handler::Code(0x4b5e73), programs: &[], callers: &["internal", "RenderSkinnedVP"], reach: Reach::Skin("RenderSkinnedVP / : skin and bump programs (ren-skins); 0x1d also binds the normalization cube map") },
    State { mode: 0x1e, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x1f, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no caller names it") },
    State { mode: 0x20, gl: Handler::Code(0x42afaa), arb: Handler::Code(0x4b5944), programs: &[], callers: &["RenderLightMapped", "RenderEnvironmentMapped", "internal", "RenderLightMappedBump*"], reach: Reach::Reset },
    State { mode: 0x21, gl: Handler::Default, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no handler in any dispatcher, no caller") },
    State { mode: 0x22, gl: Handler::Empty, arb: Handler::Default, programs: &[], callers: &["RenderSkinnedVPBlur"], reach: Reach::Skin("RenderSkinnedVPBlur (ren-skins)") },
    State { mode: 0x23, gl: Handler::Default, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no handler in any dispatcher, no caller") },
    State { mode: 0x24, gl: Handler::Default, arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("no handler in any dispatcher, no caller") },
    State { mode: 0x25, gl: Handler::Code(0x42ad60), arb: Handler::Code(0x4b5d5e), programs: &[], callers: &["RenderEMLM"], reach: Reach::Reset },
    State { mode: 0x26, gl: Handler::Code(0x42b2c0), arb: Handler::Code(0x4b61dc), programs: &[0xa7b9b4], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x27, gl: Handler::Code(0x42b3a9), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x28, gl: Handler::Code(0x42b497), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x29, gl: Handler::Code(0x42b583), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x2a, gl: Handler::Code(0x42b781), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x2b, gl: Handler::Code(0x42b97f), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x2c, gl: Handler::Code(0x42bb7d), arb: Handler::Code(0x4b62f2), programs: &[0xa7b9cc], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x2d, gl: Handler::Code(0x42bcc4), arb: Handler::Code(0x4b641d), programs: &[0xa7b9d0], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x2e, gl: Handler::Code(0x42be0b), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x2f, gl: Handler::Code(0x42bf52), arb: Handler::Code(0x4b6572), programs: &[0xa7b9d8], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x30, gl: Handler::Code(0x42c187), arb: Handler::Code(0x4b6793), programs: &[0xa7b9dc], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x31, gl: Handler::Code(0x42c3ba), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("(path 0x10: the dirt 3D texture over a bump pass; the modes 0x26 to 0x31 are its programs) and the bump passes; never returns 0x10") },
    State { mode: 0x32, gl: Handler::Code(0x42c5ed), arb: Handler::Code(0x4b69de), programs: &[0xa7b9e4], callers: &["RenderFlatVP", "RenderBumpmapFallback", "PartTriMesh::Draw", "RenderSkinnedVP", "DrawBumpedOutShellVP", "internal"], reach: Reach::Wgsl("Force sight, a highlighted Gob flat: fp_highlight, dp3(tex, c7) * c1 + c1 * c1.a, alpha tex.a * 0.8, glBlendFunc(ONE, ONE_MINUS_SRC_ALPHA), c1 the alignment colour pulsing in alpha") },
    State { mode: 0x33, gl: Handler::Code(0x42c60c), arb: Handler::Default, programs: &[], callers: &["RenderLightMapped"], reach: Reach::Dead("no ARB handler (the program the last reset disabled stays off); asked only for a highlighted Gob's lightmapped part, and no shipped creature mesh carries a lightmap (bumpscan: 0 of 26,905 meshes)") },
    State { mode: 0x34, gl: Handler::Code(0x42c6a1), arb: Handler::Code(0x4b6a5d), programs: &[0xa7b9ec], callers: &["RenderEnvironmentMapped"], reach: Reach::Wgsl("Force sight, a highlighted Gob's environment-mapped part (559 shipped creature meshes, bumpscan): fp_highlight_env, alpha 0.8") },
    State { mode: 0x35, gl: Handler::Code(0x42c7df), arb: Handler::Default, programs: &[], callers: &["RenderEMLM"], reach: Reach::Dead("no ARB handler; asked only for a highlighted Gob's lightmapped and environment-mapped part, and no shipped creature mesh carries a lightmap (bumpscan)") },
    State { mode: 0x36, gl: Handler::Code(0x42c983), arb: Handler::Default, programs: &[], callers: &["RenderBumpMapped", "internal"], reach: Reach::Dead("RenderBumpMapped / (Force sight highlight of a bump pass), unreached") },
    State { mode: 0x37, gl: Handler::Code(0x42c968), arb: Handler::Code(0x4b6c04), programs: &[0xa7b9f4], callers: &["RenderBumpMapped", "internal"], reach: Reach::Dead("RenderBumpMapped / (Force sight highlight of a bump pass), unreached") },
    State { mode: 0x38, gl: Handler::Empty, arb: Handler::Code(0x4b6e68), programs: &[0xa7b9fc], callers: &["(flat paths)", "Scene::virtual method", "internal", "internal"], reach: Reach::Wgsl("Force sight, flat: dot(tex * v0, c7) * 0.65, alpha tex.a * v0.a") },
    State { mode: 0x39, gl: Handler::Code(0x42caaa), arb: Handler::Code(0x4b6ee7), programs: &[0xa7ba00], callers: &["(RenderLightMapped)", "internal"], reach: Reach::Wgsl("Force sight, lightmap: dot(tex * lightmap + tex * v0, c7) * 0.65, alpha tex.a") },
    State { mode: 0x3a, gl: Handler::Code(0x42cb3f), arb: Handler::Code(0x4b6fda), programs: &[0xa7ba04], callers: &["(RenderEnvironmentMapped)"], reach: Reach::Wgsl("Force sight, environment: dot(tex * v0 + env * (1 - tex.a), c7) * 0.65, alpha c1.a") },
    State { mode: 0x3b, gl: Handler::Code(0x42cc87), arb: Handler::Code(0x4b7183), programs: &[0xa7ba08], callers: &["(RenderEMLM)"], reach: Reach::Wgsl("Force sight, environment + lightmap") },
    State { mode: 0x3c, gl: Handler::Code(0x42ce2b), arb: Handler::Default, programs: &[], callers: &["RenderBumpMapped", "internal"], reach: Reach::Dead("Force sight grey of RenderBumpMapped /, unreached") },
    State { mode: 0x3d, gl: Handler::Code(0x42ce10), arb: Handler::Default, programs: &[], callers: &["RenderBumpMapped", "internal"], reach: Reach::Dead("Force sight grey of RenderBumpMapped /, unreached") },
    State { mode: 0x3e, gl: Handler::Code(0x42cf49), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x3f, gl: Handler::Code(0x42d5aa), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x40, gl: Handler::Code(0x42dc12), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x41, gl: Handler::Code(0x42d030), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x42, gl: Handler::Code(0x42d698), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x43, gl: Handler::Code(0x42dd00), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x44, gl: Handler::Code(0x42d22e), arb: Handler::Code(0x4b736c), programs: &[0xa7ba1c], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x45, gl: Handler::Code(0x42d896), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x46, gl: Handler::Code(0x42defe), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x47, gl: Handler::Code(0x42d375), arb: Handler::Code(0x4b7507), programs: &[0xa7ba20], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x48, gl: Handler::Code(0x42d9dd), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x49, gl: Handler::Code(0x42e045), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the grey variants of, unreached") },
    State { mode: 0x4a, gl: Handler::Code(0x42e27a), arb: Handler::Code(0x4b77a9), programs: &[], callers: &["every path after a program: RenderFlatVP, RenderBumpmapFallback, RenderEMLM, RenderEnvironmentMapped, RenderLightMapped, the shell"], reach: Reach::Reset },
    State { mode: 0x4b, gl: Handler::Code(0x42e28e), arb: Handler::Code(0x4b7998), programs: &[0xa7ba44], callers: &["internal", "RenderSkinnedVP"], reach: Reach::Wgsl("the hologram: fp_holo, Holotex on unit 1, glBlendFunc(ONE, SRC_ALPHA); 5 shipped creatures (bumpscan: 101PER, 351NAR, 503OND)") },
    State { mode: 0x4c, gl: Handler::Code(0x42e2dd), arb: Handler::Code(0x4b7a43), programs: &[0xa7ba48], callers: &["internal", "RenderSkinnedVP"], reach: Reach::Wgsl("the hologram in Force sight: fp_holo_sight, glBlendFunc(SRC_ALPHA, ONE)") },
    State { mode: 0x4d, gl: Handler::Code(0x42e32c), arb: Handler::Code(0x4b7aee), programs: &[], callers: &["internal", "RenderSkinnedVP"], reach: Reach::Reset },
    State { mode: 0x4e, gl: Handler::Empty, arb: Handler::Code(0x4b7b78), programs: &[0xa7ba4c], callers: &["RenderFlatVP", "PartTriMesh::Draw"], reach: Reach::Wgsl("tint, flat: tex * (v0 + 2 * tint - 1), alpha tex.a") },
    State { mode: 0x4f, gl: Handler::Code(0x42e3ca), arb: Handler::Code(0x4b7bac), programs: &[0xa7ba50], callers: &["RenderEnvironmentMapped"], reach: Reach::Wgsl("tint, environment: lerp(env, tex * (v0 + 2 * tint - 1), tex.a)") },
    State { mode: 0x50, gl: Handler::Code(0x42e514), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x51, gl: Handler::Code(0x42e5fb), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x52, gl: Handler::Code(0x42e6e9), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x53, gl: Handler::Code(0x42e7d5), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x54, gl: Handler::Code(0x42e9d3), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x55, gl: Handler::Code(0x42ebd1), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x56, gl: Handler::Code(0x42edcf), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x57, gl: Handler::Code(0x42eeb8), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x58, gl: Handler::Code(0x42efa6), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x59, gl: Handler::Code(0x42f092), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x5a, gl: Handler::Code(0x42f290), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x5b, gl: Handler::Code(0x42f48e), arb: Handler::Default, programs: &[], callers: &["internal"], reach: Reach::Dead("the tinted/grey variants of the bump passes, unreached") },
    State { mode: 0x5c, gl: Handler::Empty, arb: Handler::Code(0x4b7d1f), programs: &[0xa7ba6c], callers: &["(the tint flag adds 0x24 to 0x38)"], reach: Reach::Wgsl("Force sight, tinted flat (0x38 + 0x24): dot(tex * (v0 + 2 c1 - 1), c7) * 0.65") },
    State { mode: 0x5d, gl: Handler::Empty, arb: Handler::Code(0x4b7d1f), programs: &[0xa7ba6c], callers: &["(the tint flag adds 0x24 to 0x38)"], reach: Reach::Wgsl("Force sight, tinted flat (0x38 + 0x24): dot(tex * (v0 + 2 c1 - 1), c7) * 0.65") },
    State { mode: 0x5e, gl: Handler::Code(0x42f695), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x5f, gl: Handler::Code(0x42f695), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x60, gl: Handler::Code(0x42f7f8), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x61, gl: Handler::Code(0x42f7dd), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x62, gl: Handler::Code(0x42f916), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x63, gl: Handler::Code(0x42fee2), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x64, gl: Handler::Code(0x4304b6), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x65, gl: Handler::Code(0x42fae6), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x66, gl: Handler::Code(0x4300ba), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x67, gl: Handler::Code(0x43068e), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x68, gl: Handler::Code(0x42f9ff), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x69, gl: Handler::Code(0x42ffce), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x6a, gl: Handler::Code(0x4305a2), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x6b, gl: Handler::Code(0x42fce4), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x6c, gl: Handler::Code(0x4302b8), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
    State { mode: 0x6d, gl: Handler::Code(0x43088c), arb: Handler::Default, programs: &[], callers: &[], reach: Reach::Dead("turns a mode over 0x6d into 0x5c; 0x5e and up (a tinted 0x3a, 0x3b) are no ARB handler: the part keeps the previous program") },
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GpuClass {
    /// The reference (ARB fragment and vertex programs): `AurNV2xLevelShadersAvailable` true.
    #[default]
    Amd,
    /// A card where it answers false (no ARB fragment program).
    NoNv2x,
}

impl GpuClass {
    pub fn nv2x_level_shaders(self) -> bool {
        self == GpuClass::Amd
    }

    /// `amd` (and `nv2x`, the name the NV2x-level branches had before the log answered) or `no-nv2x`.
    pub fn parse(name: &str) -> Option<GpuClass> {
        match name {
            "amd" | "nv2x" => Some(GpuClass::Amd),
            "no-nv2x" => Some(GpuClass::NoNv2x),
            _ => None,
        }
    }
}

/// What reads: the material and mesh the part draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathInputs {
    /// Material::HasBumpMap.
    pub bump_map: bool,
    pub linear_texture: bool,
    /// MdlNodeTriMesh::HasTangentBases.
    pub tangent_bases: bool,
    /// Material::HasEnvMap, or the Gob's own environment map.
    pub env_map: bool,
    /// The mesh's lightmap byte with the material's second texture loaded (an
    /// AurTextureGetTID of 0 clears it).
    pub lightmap: bool,
    /// The material's alpha.
    pub alpha: f32,
}

/// and : both 1 in the file and never written (vertex programs and
/// the lightmap path are on).
const VERTEX_PROGRAMS: bool = true;
const LIGHTMAP_PATHS: bool = true;

/// step for step: the path PartTriMesh::Draw takes. 1 RenderFlatVP, 6
/// RenderBumpmapFallback, 8 RenderEMLMVP, 0xb RenderEnvironmentMappedVP, 0xd RenderLightmappedVP
/// and 0xf RenderNormalMapped only for a linear texture, which the engine never has. No other value
/// comes out, for any inputs.
pub fn draw_path(i: PathInputs, class: GpuClass) -> u8 {
    if !(1.0 <= i.alpha) {
        return 1;
    }
    let normal_mapped = i.linear_texture && !i.tangent_bases && VERTEX_PROGRAMS && class.nv2x_level_shaders();
    if normal_mapped {
        return 0xf;
    }
    if i.lightmap && i.env_map && LIGHTMAP_PATHS {
        return 8;
    }
    if i.env_map {
        return 0xb;
    }
    if i.lightmap && LIGHTMAP_PATHS {
        return 0xd;
    }
    if i.bump_map && i.tangent_bases && VERTEX_PROGRAMS {
        return 6;
    }
    1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Switch(u8),
    Nv2xBump(u8),
    Nothing,
}

pub fn draw_branch(part_flag_29: bool, mesh_byte_190: bool, path: u8, class: GpuClass) -> Branch {
    if !part_flag_29 || !class.nv2x_level_shaders() {
        Branch::Switch(path)
    } else if !mesh_byte_190 {
        Branch::Nv2xBump(path)
    } else {
        Branch::Nothing
    }
}

/// glBlendFunc's factors the plans name.
pub const ONE: u32 = 1;
pub const ZERO: u32 = 0;
pub const SRC_ALPHA: u32 = 0x302;
pub const ONE_MINUS_SRC_ALPHA: u32 = 0x303;
pub const ONE_MINUS_SRC_COLOR: u32 = 0x301;

pub const BUMP_FALLBACK_BLEND: (u32, u32) = (ONE, ZERO);

/// draw (the hologram's vertex-program pass; part_draw.rs `hologram` is the whole function): which vertex program source
/// the state selects, the fragment modes around
/// RenderFlat, and the blend it draws with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Nv2xBumpPlan {
    /// The / word handed to VertexProgram::VertexProgram.
    pub program_selector: u32,
    /// The mode set before the draw (0x4b, or 0x4c in Force sight) and after it (0x4d).
    pub before: u8,
    pub after: u8,
    pub blend: (u32, u32),
    /// The blend put back after (SRC_ALPHA, ONE_MINUS_SRC_ALPHA).
    pub restore: (u32, u32),
}

/// plan for the path `state` PartTriMesh::Draw gave it; `None` where the switch has
/// no case (no vertex program: the function enables nothing and draws nothing).
pub fn nv2x_bump_plan(state: u8, force_sight: bool) -> Option<Nv2xBumpPlan> {
    let program_selector = match state {
        0 | 1 | 10 | 0xb => 0x00a7_bd9c,
        2 => 0x00a7_bd80,
        3 => 0x00a7_bd90,
        4 => 0x00a7_bd94,
        5 | 6 => 0x00a7_bd8c,
        0xf => 0x00a7_bac0,
        _ => return None,
    };
    let (before, blend) = if force_sight { (0x4c, (SRC_ALPHA, ONE)) } else { (0x4b, (ONE, SRC_ALPHA)) };
    Some(Nv2xBumpPlan { program_selector, before, after: 0x4d, blend, restore: (SRC_ALPHA, ONE_MINUS_SRC_ALPHA) })
}

pub const SIGHT_WEIGHTS: [f32; 3] = [0.3, 0.59, 0.11];
pub const SIGHT_SCALE: f32 = 0.65;

/// What a Force sight part's colour becomes (the grey programs of modes 0x38 to 0x3b and 0x5c):
/// `dot(colour, SIGHT_WEIGHTS) * SIGHT_SCALE` in all three channels.
pub fn force_sight_grey(rgb: [f32; 3]) -> [f32; 3] {
    let grey = (rgb[0] * SIGHT_WEIGHTS[0] + rgb[1] * SIGHT_WEIGHTS[1] + rgb[2] * SIGHT_WEIGHTS[2]) * SIGHT_SCALE;
    [grey; 3]
}

/// pair of modes per draw path: (the highlighted Gob's, the grey one's). With the
/// Gob's tint flag the grey one gains 0x24, and a result over 0x6d becomes 0x5c.
pub fn force_sight_mode(highlight_mode: u8, grey_mode: u8, highlighted: bool, tinted: bool) -> u8 {
    if highlighted {
        return highlight_mode;
    }
    if tinted {
        let mode = grey_mode as u32 + 0x24;
        return if mode > 0x6d { 0x5c } else { mode as u8 };
    }
    grey_mode
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(mode: u8) -> &'static State {
        &STATES[mode as usize]
    }

    /// 110 values, in order; the jump table of has 104 case labels (73 with code
    /// 31 empty) and 6 values that go to the common end (3, 0xc, 0x14, 0x21, 0x23, 0x24).
    #[test]
    fn the_table_has_the_dispatchers_cases() {
        assert_eq!(STATES.len(), 0x6e);
        for (i, s) in STATES.iter().enumerate() {
            assert_eq!(s.mode as usize, i);
        }
        let count = |h: fn(&State) -> Handler, want: fn(Handler) -> bool| STATES.iter().filter(|s| want(h(s))).count();
        assert_eq!(count(|s| s.gl, |h| matches!(h, Handler::Code(_))), 73);
        assert_eq!(count(|s| s.gl, |h| h == Handler::Empty), 31);
        assert_eq!(count(|s| s.gl, |h| h == Handler::Default), 6);
        let defaults: Vec<u8> = STATES.iter().filter(|s| s.gl == Handler::Default).map(|s| s.mode).collect();
        assert_eq!(defaults, [0x03, 0x0c, 0x14, 0x21, 0x23, 0x24]);
        // : `cmp mode, 0x5d; ja end`, then 37 handlers; the rest end at once.
        let arb: Vec<u8> = STATES.iter().filter(|s| matches!(s.arb, Handler::Code(_))).map(|s| s.mode).collect();
        assert_eq!(arb.len(), 37);
        assert!(arb.iter().all(|m| *m <= 0x5d));
        assert!(STATES[0x5e..].iter().all(|s| s.arb == Handler::Default));
        // 0x5c and 0x5d share one handler (the tinted grey flat program); every other handler is its own.
        assert_eq!(state(0x5c).arb, state(0x5d).arb);
        let mut handlers: Vec<Handler> = STATES.iter().map(|s| s.arb).filter(|h| matches!(h, Handler::Code(_))).collect();
        handlers.sort_by_key(|h| if let Handler::Code(a) = h { *a } else { 0 });
        handlers.dedup();
        assert_eq!(handlers.len(), 36);
    }

    /// The states the engine draws are exactly the ones the AMD chain's draw functions ask for:
    /// every mode named Wgsl has an ARB handler (and a program unless it only resets state), no
    /// mode a reachable draw function names is Dead, and the resets bind no program.
    #[test]
    fn the_verdicts_agree_with_the_handlers() {
        for s in &STATES {
            match s.reach {
                Reach::Wgsl(_) => {
                    assert!(matches!(s.arb, Handler::Code(_)), "mode {:#x}", s.mode);
                    assert!(!s.programs.is_empty(), "mode {:#x}", s.mode);
                }
                Reach::Reset => assert!(s.programs.is_empty(), "mode {:#x}", s.mode),
                Reach::Dead(why) => assert!(!why.is_empty()),
                _ => {}
            }
        }
        let wgsl: Vec<u8> = STATES.iter().filter(|s| matches!(s.reach, Reach::Wgsl(_))).map(|s| s.mode).collect();
        assert_eq!(wgsl, [0x13, 0x16, 0x1a, 0x32, 0x34, 0x38, 0x39, 0x3a, 0x3b, 0x4b, 0x4c, 0x4e, 0x4f, 0x5c, 0x5d]);
        let slots: Vec<(u8, u32)> = wgsl.iter().map(|m| (*m, state(*m).programs[0])).collect();
        assert_eq!(
            slots,
            [
                (0x13, 0xa7b984),
                (0x16, 0xa7b994),
                (0x1a, 0xa7b980),
                (0x32, 0xa7b9e4),
                (0x34, 0xa7b9ec),
                (0x38, 0xa7b9fc),
                (0x39, 0xa7ba00),
                (0x3a, 0xa7ba04),
                (0x3b, 0xa7ba08),
                (0x4b, 0xa7ba44),
                (0x4c, 0xa7ba48),
                (0x4e, 0xa7ba4c),
                (0x4f, 0xa7ba50),
                (0x5c, 0xa7ba6c),
                (0x5d, 0xa7ba6c),
            ]
        );
        for m in (0x26..0x32).chain(0x3e..0x4a).chain(0x50..0x5c) {
            assert!(matches!(state(m).reach, Reach::Dead(_)), "mode {m:#x}");
        }
        let dirt: Vec<u8> = STATES.iter().filter(|s| s.programs.iter().any(|p| [0xa7b9b4, 0xa7b9cc, 0xa7b9d0, 0xa7b9d8, 0xa7b9dc, 0xa7ba20].contains(p))).map(|s| s.mode).collect();
        assert!(!dirt.is_empty() && dirt.iter().all(|m| matches!(state(*m).reach, Reach::Dead(_))), "{dirt:x?}");
        // The highlighted Gob's Force sight modes: 0x32 and 0x34 drawn, 0x33 and 0x35 no handler and no data.
        assert!(matches!(state(0x32).reach, Reach::Wgsl(_)) && matches!(state(0x34).reach, Reach::Wgsl(_)));
        assert!(matches!(state(0x33).reach, Reach::Dead(_)) && matches!(state(0x35).reach, Reach::Dead(_)));
        assert!(STATES.iter().all(|s| !matches!(s.reach, Reach::Missing(_) | Reach::Nv2x(_))), "nothing the reference reaches is left undrawn");
        // The resets.
        let resets: Vec<u8> = STATES.iter().filter(|s| s.reach == Reach::Reset).map(|s| s.mode).collect();
        assert_eq!(resets, [0x00, 0x20, 0x25, 0x4a, 0x4d]);
    }

    fn inputs() -> PathInputs {
        PathInputs { bump_map: false, linear_texture: false, tangent_bases: false, env_map: false, lightmap: false, alpha: 1.0 }
    }

    #[test]
    fn the_draw_path_is_one_of_six() {
        let amd = GpuClass::Amd;
        assert_eq!(draw_path(inputs(), amd), 1);
        assert_eq!(draw_path(PathInputs { alpha: 0.99, env_map: true, lightmap: true, ..inputs() }, amd), 1, "alpha under 1 is always path 1");
        assert_eq!(draw_path(PathInputs { env_map: true, ..inputs() }, amd), 0xb);
        assert_eq!(draw_path(PathInputs { lightmap: true, ..inputs() }, amd), 0xd);
        assert_eq!(draw_path(PathInputs { env_map: true, lightmap: true, ..inputs() }, amd), 8);
        assert_eq!(draw_path(PathInputs { bump_map: true, tangent_bases: true, ..inputs() }, amd), 6);
        assert_eq!(draw_path(PathInputs { bump_map: true, ..inputs() }, amd), 1, "no tangent bases, no path 6");
        // The environment map beats the bump map; the lightmap alone beats it too.
        assert_eq!(draw_path(PathInputs { bump_map: true, tangent_bases: true, env_map: true, ..inputs() }, amd), 0xb);
        assert_eq!(draw_path(PathInputs { bump_map: true, tangent_bases: true, lightmap: true, ..inputs() }, amd), 0xd);
        // Path 0xf: a linear texture without tangent bases, only with NV2x-level shaders (the condition as
        // the engine has it; its linear texture is constant false, so the engine never takes it).
        let linear = PathInputs { linear_texture: true, ..inputs() };
        assert_eq!(draw_path(linear, GpuClass::NoNv2x), 1);
        assert_eq!(draw_path(linear, amd), 0xf);
        assert_eq!(draw_path(PathInputs { env_map: true, lightmap: true, ..linear }, amd), 0xf);
        assert_eq!(draw_path(PathInputs { tangent_bases: true, ..linear }, amd), 1);
        // Every combination lands in the set.
        for bits in 0..64u32 {
            let i = PathInputs { bump_map: bits & 1 != 0, linear_texture: bits & 2 != 0, tangent_bases: bits & 4 != 0, env_map: bits & 8 != 0, lightmap: bits & 16 != 0, alpha: if bits & 32 != 0 { 1.0 } else { 0.5 } };
            for class in [GpuClass::Amd, GpuClass::NoNv2x] {
                assert!([1, 6, 8, 0xb, 0xd, 0xf].contains(&draw_path(i, class)), "{i:?}");
            }
        }
        // A NaN alpha is not >= 1: path 1.
        assert_eq!(draw_path(PathInputs { alpha: f32::NAN, env_map: true, ..inputs() }, amd), 1);
    }

    #[test]
    fn the_nv2x_branch_needs_the_part_flag_and_the_class() {
        assert_eq!(draw_branch(true, false, 1, GpuClass::NoNv2x), Branch::Switch(1));
        assert_eq!(draw_branch(false, false, 0xb, GpuClass::Amd), Branch::Switch(0xb));
        assert_eq!(draw_branch(true, false, 1, GpuClass::Amd), Branch::Nv2xBump(1));
        assert_eq!(draw_branch(true, true, 6, GpuClass::Amd), Branch::Nothing);
    }

    /// : the vertex program per state, modes 0x4b / 0x4d around the draw (0x4c in Force
    /// sight), the blends (1, 0x302) / (0x302, 1), the blend restored to (0x302, 0x303).
    #[test]
    fn the_nv2x_bump_plan() {
        let p = nv2x_bump_plan(1, false).unwrap();
        assert_eq!((p.program_selector, p.before, p.after, p.blend, p.restore), (0xa7bd9c, 0x4b, 0x4d, (1, 0x302), (0x302, 0x303)));
        let p = nv2x_bump_plan(0xf, true).unwrap();
        assert_eq!((p.program_selector, p.before, p.blend), (0xa7bac0, 0x4c, (0x302, 1)));
        assert_eq!(nv2x_bump_plan(6, false).unwrap().program_selector, 0xa7bd8c);
        assert_eq!(nv2x_bump_plan(5, false).unwrap().program_selector, 0xa7bd8c);
        assert_eq!(nv2x_bump_plan(2, false).unwrap().program_selector, 0xa7bd80);
        assert_eq!(nv2x_bump_plan(3, false).unwrap().program_selector, 0xa7bd90);
        assert_eq!(nv2x_bump_plan(4, false).unwrap().program_selector, 0xa7bd94);
        assert_eq!(nv2x_bump_plan(0xb, false).unwrap().program_selector, 0xa7bd9c);
        assert_eq!(nv2x_bump_plan(10, false).unwrap().program_selector, 0xa7bd9c);
        for s in [7, 8, 9, 0xc, 0xd, 0xe, 0x10, 0x20] {
            assert!(nv2x_bump_plan(s, false).is_none());
        }
        assert_eq!(BUMP_FALLBACK_BLEND, (1, 0));
    }

    /// modes: the highlighted Gob's own; a tinted grey one adds 0x24 (0x38 becomes
    /// 0x5c, the tinted flat grey program), and a mode over 0x6d is 0x5c.
    #[test]
    fn force_sight_modes() {
        assert_eq!(force_sight_mode(0x32, 0x38, true, false), 0x32);
        assert_eq!(force_sight_mode(0x32, 0x38, false, false), 0x38);
        assert_eq!(force_sight_mode(0x32, 0x38, false, true), 0x5c);
        assert_eq!(force_sight_mode(0x34, 0x3a, false, true), 0x5e);
        assert_eq!(force_sight_mode(0x37, 0x6e, false, true), 0x5c);
        // The grey of white is 0.65 * (0.3 + 0.59 + 0.11) = 0.65 and of one channel its weight.
        assert!((force_sight_grey([1.0; 3])[0] - 0.65).abs() < 1e-6);
        assert!((force_sight_grey([0.0, 1.0, 0.0])[1] - 0.59 * 0.65).abs() < 1e-6);
    }

    #[test]
    fn gpu_class_names() {
        assert_eq!(GpuClass::parse("amd"), Some(GpuClass::Amd));
        assert_eq!(GpuClass::parse("nv2x"), Some(GpuClass::Amd));
        assert_eq!(GpuClass::parse("no-nv2x"), Some(GpuClass::NoNv2x));
        assert_eq!(GpuClass::parse("nv"), None);
        assert_eq!(GpuClass::default(), GpuClass::Amd);
        assert!(GpuClass::default().nv2x_level_shaders(), "the reference's logged answer");
    }
}
