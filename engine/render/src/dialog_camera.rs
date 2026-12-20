/// GetCameraAnimationName: the name of the camera model's animation a node's
/// CameraAnimation plays ( plays it on the conversation's camera model and puts
/// the camera on its "camerahook"). 1000..1127 are "cut001".."cut128", 1200..1327 the same
/// with "w" after the number, 1400..1527 with "l", 1600..1727 with "wl"; anything else
/// (0x2772 too) is "none". the game's table has one slip, kept here: the 29th of each group is
/// "cut039" ("cut039w",...), not "cut029", so "cut029*" is never asked for and "cut039*"
/// answers two numbers.
pub fn camera_animation_name(id: u16) -> String {
    let (suffix, n) = match id {
        1000..=1127 => ("", id - 1000),
        1200..=1327 => ("w", id - 1200),
        1400..=1527 => ("l", id - 1400),
        1600..=1727 => ("wl", id - 1600),
        _ => return "none".to_string(),
    };
    let number = if n == 28 { 39 } else { n + 1 };
    format!("cut{number:03}{suffix}")
}

/// : whether a camera animation loops ( plays it with flags 2 when it
/// does, 3, once, when not): the "l" and "wl" groups, 1400..1727 (the gap 1528..1599 too).
pub fn camera_animation_loops(id: u16) -> bool {
    (0x578..=0x6bf).contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_animation_names_keep_expected_slip() {
        assert_eq!(camera_animation_name(1000), "cut001");
        assert_eq!(camera_animation_name(1027), "cut028");
        assert_eq!(camera_animation_name(1028), "cut039");
        assert_eq!(camera_animation_name(1038), "cut039");
        assert_eq!(camera_animation_name(1127), "cut128");
        assert_eq!(camera_animation_name(1128), "none");
        assert_eq!(camera_animation_name(1200), "cut001w");
        assert_eq!(camera_animation_name(1428), "cut039l");
        assert_eq!(camera_animation_name(1727), "cut128wl");
        assert_eq!(camera_animation_name(0x2772), "none");
        assert_eq!(camera_animation_name(999), "none");
        assert!(camera_animation_loops(1400) && camera_animation_loops(1550) && camera_animation_loops(1727));
        assert!(!camera_animation_loops(1399) && !camera_animation_loops(1728) && !camera_animation_loops(1000));
    }
}
