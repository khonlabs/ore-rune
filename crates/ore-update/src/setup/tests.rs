use rune_update::win_install::{SetupMeta, read_overlay_from_bytes};

use super::{product, put_together};

/// The smallest 64-bit Windows program Rune's reader takes for one: its headers, and `body` after.
fn program(body: &[u8]) -> Vec<u8> {
    const PE: usize = 0x80;
    const OPTIONAL: usize = PE + 24;
    const OPTIONAL_SIZE: u16 = 240;
    let mut program = vec![0; OPTIONAL + usize::from(OPTIONAL_SIZE)];
    let mut put = |at: usize, bytes: &[u8]| program[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"MZ");
    put(0x3c, &(PE as u32).to_le_bytes());
    put(PE, b"PE\0\0");
    put(PE + 20, &OPTIONAL_SIZE.to_le_bytes());
    // PE32+, with its sixteen data directories, all empty.
    put(OPTIONAL, &0x020b_u16.to_le_bytes());
    put(OPTIONAL + 108, &16_u32.to_le_bytes());
    program.extend_from_slice(body);
    program
}

#[test]
fn setup_is_the_launcher_carrying_the_release_as_it_is() {
    let launcher = program(b"the launcher's own code");
    let zip = b"PK, the release the updater takes too";

    let setup = put_together(launcher.clone(), zip, "0.4.2").expect("put together");

    assert!(setup.starts_with(&launcher), "the launcher runs as it was built");
    let carried = read_overlay_from_bytes(&setup).expect("whole").expect("carries a release");
    let start = carried.footer.payload_offset as usize;
    assert_eq!(&setup[start..start + carried.footer.payload_len as usize], zip);
    assert_eq!(carried.meta, SetupMeta::from_product(&product("0.4.2")));
}

#[test]
fn setup_installs_ore_as_its_updater_and_uninstaller_know_it() {
    let setup = put_together(program(b""), b"PK", "0.4.2").expect("put together");
    let carried = read_overlay_from_bytes(&setup).expect("whole").expect("carries a release");

    // What the installer registers: what it carries, over what it was built knowing.
    let installed = carried.meta.merge_onto(&product("0.4.1"));

    assert_eq!(installed, product("0.4.2"));
    assert_eq!(installed.app_id, "com.khonlabs.ore", "another id would install a second Ore");
    assert_eq!(installed.folder, "Ore");
    assert_eq!(installed.exe, "ore.exe");
    assert_eq!(installed.publisher, "Khon Labs");
    assert!(installed.effective_schemes().is_empty(), "mailto: is Ore's own to register");
}

#[test]
fn what_would_not_install_is_not_put_together() {
    assert!(put_together(b"not a program".to_vec(), b"PK", "0.4.2").is_err());
    assert!(put_together(program(b""), b"", "0.4.2").is_err(), "no release to carry");
}
