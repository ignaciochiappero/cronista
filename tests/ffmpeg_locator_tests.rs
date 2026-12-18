// These cases use Windows path semantics (`C:\...` prefixes), so they only run on Windows.
#![cfg(windows)]

use cronista::engine::ffmpeg_locator::common_ffmpeg_locations;
use std::path::Path;

// F1: any user can create folders at the root of C:\, so a fallback there would let
// another account plant an ffmpeg.exe that Cronista then runs as the victim.

#[test]
fn fallback_locations_are_only_admin_or_user_owned_folders() {
    let local_app_data = Path::new(r"C:\Users\me\AppData\Local");
    let user_profile = Path::new(r"C:\Users\me");
    let locations = common_ffmpeg_locations(local_app_data, user_profile);

    assert!(!locations.is_empty());
    for p in &locations {
        assert!(
            p.starts_with(r"C:\Program Files") || p.starts_with(user_profile),
            "{} is not in an admin-only or per-user folder",
            p.display()
        );
    }
}

#[test]
fn the_root_ffmpeg_folder_is_not_a_fallback() {
    let locations = common_ffmpeg_locations(Path::new(r"C:\Users\me\AppData\Local"), Path::new(r"C:\Users\me"));
    assert!(!locations.iter().any(|p| p.starts_with(r"C:\ffmpeg")));
}
