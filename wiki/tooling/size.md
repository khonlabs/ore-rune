---
sources:
  - Cargo.toml
  - apps/desktop/Cargo.toml
  - apps/patch
  - scripts/release/linux.sh
  - scripts/release/macos.sh
  - scripts/release/patches.sh
  - scripts/release/windows.sh
---

# ขนาดของแอป

เกี่ยวข้อง: [Release](release.md), [Bump Rune](rune.md), [อัปเดต Ore](../app/updates.md)

ผู้ใช้โหลด Ore ทั้งไฟล์ตอนติดตั้ง ทุกครั้งที่อัปเดตบน Linux และเมื่อไม่มี [patch](#ไฟล์ดาวน์โหลด) ที่ใช้ได้บน Mac และ Windows ขนาดจึงเป็นค่าใช้จ่ายที่จ่ายซ้ำ.
วัดบน Linux x86_64 (2026-12-23):

| | ก่อน (`5780425`) | หลัง |
| --- | --- | --- |
| `ore` ที่ส่งให้ผู้ใช้ | 69.5 MB | 53.8 MB |
| บีบแล้ว (deflate) | 32.7 MB | 26.0 MB |

## ขนาดประกอบจากอะไร

ราวครึ่งหนึ่งของไฟล์คือโค้ดและข้อมูลของ Rune (ราว 27 MB) โค้ดของ Ore เองมีราว 7 MB: ตัดบรรทัดใน Ore ช่วยให้อ่านง่ายขึ้น แต่แทบไม่ทำให้แอปเล็กลง. ก้อนข้อมูลที่ใหญ่ที่สุดคือ shader
ของ Vulkan ใน `rune-gpu` (1.5 MB) และฟอนต์ Inter สามน้ำหนัก (0.6 MB) ซึ่งใช้ทั้งคู่. ตารางสำหรับ unwind เมื่อ panic มีราว 5.4 MB

## อะไรทำให้มันเล็ก

- **`opt-level = "s"`** ใน `[profile.release]` ที่ลดได้ส่วนใหญ่มาจากตรงนี้ เพราะโค้ดส่วนใหญ่ทำงานครั้งเดียวต่อการกดหนึ่งครั้ง ไม่ได้วนในลูป.
  `aws-lc-sys` เห็น `"s"` แล้ว build แบบเล็กของมันเอง (`OPENSSL_SMALL`: ตารางของ elliptic curve เล็กลง ไม่มี AES-GCM แบบ AVX-512) เหลือราว 1 MB; เข้ารหัสช้าลง
  (ไม่ได้วัด) แต่เวลาของการต่อ server เกือบทั้งหมดคือรอ network
- **`lto = "fat"`, `codegen-units = 1`** ทิ้งโค้ดที่ไม่มีใครเรียกข้าม crate และ **`strip = "symbols"`** เอาชื่อ function ออก (13 MB) script ของ release จึงไม่ต้อง strip เอง
- **feature ของ Rune** เลือกทีละตัวใน root `Cargo.toml` แทน default: ไม่มีวิดีโอ เสียง PDF และ browser. LTO ทิ้งส่วนใหญ่ของมันอยู่แล้ว จึงได้คืนแค่ราว 0.3 MB แต่
  ไม่ต้อง compile
- **feature `tools`** ของ `ore-desktop` (`--snap`, `--tree` และที่เหลือของ `rune/devtools`) เปิดไว้สำหรับคนที่ทำ Ore; script ของ release build ด้วย
  `--no-default-features`. demo และ scene มีเฉพาะ debug build

## อะไรที่ยัง build ให้เร็ว

`[profile.release.package.*]` ที่ `opt-level = 3` คือสิ่งที่วนในลูปแน่น: ชุดที่ Rune เลือกให้แอปของมันเอง (วาดด้วย CPU, จัดวาง, การเคลื่อนไหว, SVG, shape ตัวอักษร), SQLite, `ore-layout` และ
`ore-core` ซึ่งไล่ดูเมลทั้งหมด. วัดด้วย `scale_of_mail` (`apps/desktop/src/app/scale.rs`, 50,000 ฉบับ, ms ที่ดีที่สุดจากสามรอบ):

| | ทุกอย่างที่ 3 | `"s"` ไม่มี `ore-core` | `"s"` กับ `ore-core` ที่ 3 |
| --- | --- | --- | --- |
| รับเมลเข้า | 486 | 547 | 491 |
| เปิดหน้าต่าง | 613 | 717 | 659 |
| เปิด mailbox อื่น | 58.2 | 75.6 | 60.7 |
| เลื่อน list | 5.8 | 4.7 | 4.8 |
| เมลถัดไป | 49.5 | 41.5 | 40.7 |

คอลัมน์แรกคือ `5780425` ซึ่งใช้ Rune ตัวเก่า: ที่เลื่อนและเปลี่ยนเมลเร็วขึ้นมาจาก Rune ตัวใหม่. `ore-core` ที่ 3 ทำให้ไฟล์ใหญ่ขึ้น 0.4 MB; `ore-store` ที่ 3 ได้คืนแค่ 5 ms จาก 130 ms ตอนอ่านไฟล์ จึงไม่ได้อยู่ในชุด.
ก่อนเพิ่ม crate เข้าชุดนี้ให้วัดแบบเดียวกัน: `cargo test --profile release-quick -p ore-desktop scale_of_mail -- --ignored --nocapture`

## ไฟล์ดาวน์โหลด

อัปเดตบน Mac และ Windows ดาวน์โหลดแค่ patch จากตัวที่มีอยู่ ([อัปเดต Ore](../app/updates.md), [Release](release.md)). วัดกับไฟล์ที่ release ไปแล้ว (2026-12-24, MB):

| | Mac: zip | Mac: patch | Windows: zip | Windows: patch |
| --- | --- | --- | --- | --- |
| v0.31.0 → v0.32.0 | 27.2 | 4.8 | 30.3 | 5.6 |
| v0.30.0 → v0.32.0 | 27.2 | 6.0 | 30.3 | ไม่ได้วัด |
| v0.32.0 → v0.33.0 | 22.2 | 16.7 | 24.1 | 21.5 (ไม่ส่ง) |

v0.33.0 เปลี่ยน `opt-level` และ Rune โค้ดเครื่องจึงใหม่เกือบทั้งไฟล์: release ที่เปลี่ยน profile, toolchain หรือ rev ของ Rune ได้ patch ใหญ่หรือไม่ได้เลย ส่วน release
ธรรมดาเล็กลงสี่ถึงหกเท่า แม้ข้ามไปหลาย release

- **DMG บีบด้วย LZMA** (`ULMO`, macOS 10.15 ขึ้นไป) แทน zlib ของ create-dmg: บีบ block ของ v0.33.0 ใหม่ได้ 16.9 MB จาก 22.7 MB. ขนาดจริงดูใน log ของ workflow เพราะ
  `hdiutil` มีแต่บน Mac
- **zip** อยู่ที่สุดของ deflate แล้ว: 7-Zip แบบช้าที่สุดได้คืน 0.04%, zlib ระดับ 9 ใน zip ของ Mac ได้ 0.2%. `setup.exe` คือ zip เดียวกันกับโปรแกรมเล็ก ๆ อีก 1 MB
- **AppImage** บีบด้วย zstd ระดับ 19 ใน block 1 MiB; ระดับ 22 เล็กลงไม่ถึง 0.02%

## วัดอย่างไร

```sh
cargo install cargo-bloat --locked
CARGO_PROFILE_RELEASE_STRIP=none cargo bloat --release -p ore-desktop --bin ore --no-default-features --crates
```

ไม่มี `STRIP=none` มันไม่เห็นชื่ออะไรเลย. ไม่ใส่ `--crates` จะได้ทีละ function. ขนาดที่ผู้ใช้ได้จริงคือไฟล์หลัง `strip` และ script ของ release พิมพ์ขนาดของไฟล์ดาวน์โหลดทุกครั้ง

## ที่คิดแล้วไม่ทำ

- **`panic = "abort"`** ได้ราว 5 MB แต่ outbox (`apps/desktop/src/app/outbox.rs`) และ Rune รับ panic ไว้เพื่อทำงานต่อ: การส่งที่ล้มต้องไม่พาทั้งแอปล้มไปกับ draft ที่เปิดอยู่
- **รวม function ที่เหมือนกันตอน link** (`--icf=all` ของ lld) ได้ 0.5 MB และ `--icf=safe` ไม่ได้เลย ไม่คุ้มกับ flag เฉพาะ platform
- **ตัด WGSL compiler ของ Rune** (0.6 MB) Rune มี shader ที่ compile ไว้แล้ว แต่เราลองกับการ์ดจอทุกแบบไม่ได้ว่าไม่มีตัวไหนต้องใช้มัน
- **`ring` แทน `aws-lc`** ได้คืนไม่ถึง 1 MB และทิ้งตัวที่ rustls ใช้เป็นหลัก
- **relocation แบบบีบ** (`-z pack-relative-relocs`) ได้ไม่เกิน 1.4 MB แต่ต้องมี glibc 2.36 ขณะที่ Ore รองรับ 2.35
- **`rune::credentials` แทน `keyring`** ที่เก็บรหัสผ่านต้องอ่านของที่ผู้ใช้เก็บไว้แล้วได้ ขนาดที่ได้คืนเล็กเกินกว่าจะเสี่ยง
- **patch ของ AppImage** AppImage ที่บีบแล้วสองตัวแทบไม่มีอะไรเหมือนกัน: v0.31.0 → v0.32.0 ได้ patch 28.5 MB จาก 28.9 MB. ถ้าไม่บีบ patch เหลือ 5.4 MB แต่ทั้งไฟล์โตเป็น
  55 MB (v0.33.0 จาก 23.3 MB) ซึ่งทุกคนที่ติดตั้งใหม่หรือห่างเกินกว่าจะมี patch ต้องจ่าย
- **`.tar.zst` แทน zip ให้ updater** เล็กลง 21% บน Mac (17.6 จาก 22.2 MB) และ 17% บน Windows (19.9 จาก 24.1 MB) และ updater ตัวที่ออกไปแล้วอ่านได้ตามโค้ดของมัน. แต่
  บน Mac ไม่มี zip ให้ถอยกลับไปใช้ถ้ามันอ่านไม่ได้จริง copy เก่าทุกตัวจะอัปเดตไม่ได้อีก และที่ได้คืนเหลือเฉพาะคนที่ไม่มี patch: ลองกับ Mac จริงก่อนจึงจะคุ้มทำ
