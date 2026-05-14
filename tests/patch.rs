use rompatcher_rs::patch::{self};
use sha1::Digest;
use std::path::Path;

struct PatchTestCase {
    patch_filename: &'static str,
    rom_sha1: &'static str,
    output_sha1: &'static str,
}

const TESTCASES: &[PatchTestCase] = &[
    PatchTestCase {
        patch_filename: "Pokemon_Sienna_(Complete)_(FireRed).ips",
        rom_sha1: "41cb23d8dccc8ebd7c649cd8fbb58eeace6e2fdc",
        output_sha1: "1424d7c5eb1327f9c3a5a4e227f2be7ba8642fa7",
    },
    PatchTestCase {
        patch_filename: "Pokemon_HeartAndSoul_(v1.2.1)_(Emerald).ups",
        rom_sha1: "f3ae088181bf583e55daf962a92bb46f4f1d07b7",
        output_sha1: "a4be81f8330d7f223a3ab847c3da822fe6f8a2e0",
    },
    PatchTestCase {
        patch_filename: "Pokemon_Crystal_Legacy_(v1.3.1)_(Crystal).bps",
        rom_sha1: "f4cd194bdee0d04ca4eac29e09b8e4e9d818c133",
        output_sha1: "74a6727e4406c35bc2d4f81347a5c5fdb8970663",
    },
    PatchTestCase {
        patch_filename: "Pokemon_Blaze_Black_2_Redux_Complete_v1.4.1.xdelta",
        rom_sha1: "e51e6dfb8678a3d19dcd2a10691b96a569ca0abb",
        output_sha1: "3a51c56e46280edc9bac1c30d0d1ab899b760076",
    },
];

#[test]
fn test_patches() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let db_path = manifest.join("db");
    let db = rompatcher_rs::db::init(&db_path).expect("Failed to open database");

    let patches_dir = manifest.join("patches");
    let roms_path = manifest.join("roms");

    assert!(patches_dir.exists(), "patches dir missing");
    assert!(roms_path.exists(), "roms dir missing");

    for tc in TESTCASES {
        let patch_path = patches_dir.join(tc.patch_filename);
        let patch_data = std::fs::read(&patch_path).expect("Failed to read patch");
        let metadata = rompatcher_rs::db::get_rom(&db, tc.rom_sha1).expect("ROM not found");
        let rom_data = rompatcher_rs::scanner::read_rom_data(&roms_path, &metadata)
            .expect("Failed to read ROM");
        let output =
            patch::apply_patch_bytes(&patch_data, &rom_data).expect("Patch application failed");
        let output_sha1 = hex::encode(sha1::Sha1::digest(&output).as_slice());
        assert_eq!(
            output_sha1, tc.output_sha1,
            "Output SHA1 mismatch for {}",
            tc.patch_filename
        );
    }
}
