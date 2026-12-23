---
sources:
  - .github/workflows/release.yml
  - scripts/release
  - apps/setup
---

# Release

เกี่ยวข้อง: [อัปเดต Ore](../app/updates.md), [Bump Rune](rune.md), [ขนาดของแอป](size.md)

- **release (`.github/workflows/release.yml`)** — workflow เดียวของ repo: push เข้า main เป็น release ตาม Conventional Commits ตั้งแต่ tag `v<version>`
  ล่าสุด: `feat:` ขึ้น minor, `fix:` ขึ้น patch, `type!:` หรือ `BREAKING CHANGE:` ขึ้น major, อย่างอื่นไม่ release; ตั้ง version ตอน build ด้วย
  `scripts/release/set-version.sh` (ไม่ commit); notes = `ReleaseNotes/<version>.html` ถ้ามี ไม่งั้นชื่อ `feat:`/`fix:` ตั้งแต่ tag ก่อน;
  publish สร้าง tag และ GitHub Release ให้; หรือ Run workflow + publish;
  pull request ที่แก้ release ลองด้วย profile `release-quick` และไม่ publish; Mac sign ด้วย Developer ID ของ Khon Labs และ notarize แล้ว
  (ถ้าไม่มี secret ของการ sign มันไม่ล้ม แต่ sign แบบ ad hoc: macOS ถามก่อนเปิดครั้งแรก และ keychain ถามใหม่ทุกครั้งที่อัปเดต เพราะ signature เปลี่ยนทุก build)
  - `scripts/release/macos.sh` (runner `macos-15-intel`) — build `aarch64-apple-darwin` (macOS 13+), ประกอบ `Ore.app` จาก
    `apps/desktop/bundle/`, sign แบบ ad hoc (`UNSIGNED=1`) หรือด้วย Developer ID ที่หมดอายุช้าสุด (hardened runtime; CI import
    .p12 ลง keychain ชั่วคราว) และ
    เช็กกับ requirement เดียวกับ updater, notarize (API key, Apple ID หรือ keychain profile) + staple app, zip ให้ updater,
    DMG (create-dmg, `scripts/dmg/`), notarize + staple DMG
    - runner เป็น Mac แบบ Intel เพราะ GitHub มีเครื่อง Apple silicon ไม่พอ และยกเลิก job ที่รอเครื่องครบ 15 นาที (`The job was not acquired by Runner`:
      [community #211885](https://github.com/orgs/community/discussions/211885)) release จึงล้มทั้งที่โค้ดไม่ผิด. ไม่เสียอะไร: script บอก target เอง และไม่มีขั้นไหนเปิดแอป
      — ที่ลองคือการติดตั้ง ไม่ใช่การเปิด (เครื่อง Intel เปิดแอป arm64 ไม่ได้)
      ใช้ได้ถึงปี 2027: GitHub เลิก image ของ macOS 15 วันที่ 29 พ.ย. 2027 ([runner-images #15456](https://github.com/actions/runner-images/issues/15456))
    - อยู่ที่ macOS 15 เพื่อ link กับ SDK เดิม: สิ่งที่ระบบวาดให้แอป (ขอบหน้าต่าง, เมนู, dialog) เปลี่ยนหน้าตาเมื่อ link กับ SDK 26
  - `scripts/release/windows.sh` (runner `windows-2022`, Git Bash) — build `x86_64-pc-windows-msvc`, zip ของ `ore.exe` ให้
    updater, แล้ว `setup.exe` = ตัวติดตั้ง (`apps/setup`) ที่มี zip ไฟล์เดียวกันนั้นต่อท้าย ประกอบโดย `ore-setup-pack`; ยังไม่ sign (เมื่อ sign ต้อง sign หลังประกอบ);
    C runtime อยู่ในโปรแกรมทั้งสองเอง (`+crt-static` ใน `.cargo/config.toml`) จึงไม่ต้องมี Visual C++ Redistributable
    - ไม่ใช้ `rune bundle --format win-setup` เพราะมันเอา `ore.exe` ทั้งตัวที่ไม่บีบมาเป็นตัวติดตั้ง ไฟล์จึงมี Ore สองชุด: v0.32.0 หนัก 99.7 MiB
      ทั้งที่ zip หนัก 28.9 MiB
    - ลองบน Linux ได้โดยไม่ต้องมี Windows: `cargo build --target x86_64-pc-windows-gnu -p ore-setup` (mingw-w64) แล้วประกอบกับ zip ที่มี `ore.exe`
      ตัวแทนซึ่งเรียก `ore_update::run_if_asked` และติดตั้ง ถอนการติดตั้งใต้ wine (wine 9.0 ของ Ubuntu ล้มตั้งแต่เริ่มถ้าตั้ง `TMPDIR` ไว้).
      ที่ runner ของ Windows เท่านั้นบอกได้คือ link ด้วย MSVC, ไอคอนและ version ในไฟล์ และ `ore.exe` ตัวจริง
  - ทุก run ลองติดตั้งจริงบน runner: Mac เปิด DMG, copy Ore.app ออกมาเช็ก signature, arm64, library, zip ของ updater;
    Windows ติดตั้งแบบ silent, เช็ก folder, Start menu, `mailto:`, ไม่พึ่ง VCRUNTIME140, ลองเปิด, แล้วถอนการติดตั้ง
  - ไฟล์ของ release อยู่ใน GitHub release `v<version>` ของ ore-rune (workflow สร้างก่อน) ไม่อยู่ใน repo updates
  - `scripts/release/publish.sh` — ไม่รับ build ที่ quick, หน้าที่มีแล้ว, หรือ version ที่ไม่ใหม่กว่า feed; เขียนหน้า notes ลง
    `updates/public/ore/releases/` พร้อมลิงก์ดาวน์โหลดไปที่ asset ของ GitHub release แล้วเขียน `release.json` (url ของ zip/AppImage ก็ชี้
    ไปที่ asset) และ `stable/latest.json` ที่ `rune-update-sign` sign ด้วย secret `ORE_UPDATE_SIGNING_KEY` เป็นอย่างสุดท้าย
    (ไม่มี key ไม่ publish) และลบหน้าของ release ก่อน — feed เก็บแค่ release ล่าสุด; ไม่วางข้าง `appcast.xml` ของ Ore (Swift)
    เพราะ `generate_appcast` เอาทุก archive ใน folder นั้นไปเสนอให้ copy ของ Swift; workflow commit + push repo updates (deploy key)
  - ไฟล์เกิน 100 MiB ไม่ปล่อย ยกเว้น `setup.exe` ซึ่งได้ถึง 150 MiB. zip และ `setup.exe` มี Ore ชุดเดียวที่บีบแล้ว จึงหนักใกล้กัน (ราว 26 MiB):
    `setup.exe` ที่หนักกว่า zip มาก แปลว่ามี Ore ชุดที่สองติดมา
  - `ore` ทุกระบบ build โดยไม่มีเครื่องมือของคนที่ทำ Ore และ profile ตัดชื่อ function ออกเอง ([ขนาดของแอป](size.md))
  - `scripts/release/linux.sh` — AppImage x86_64 บน Ubuntu 22.04 (glibc 2.35 ขึ้นไป) ซึ่ง updater ใช้ไฟล์เดียวกัน; ยังไม่ sign
  - `scripts/release/notices.sh <target> <file>` — third-party notices จาก `Cargo.lock` ด้วย cargo-about; licence ที่ `about.toml`
    ไม่รับ หรือไฟล์ licence ที่เปลี่ยนไปหลังอ่าน หยุด release
  - `scripts/release/rune-rev.sh` — ติดตั้งเครื่องมือของ Rune (`rune-update-sign`) ที่ rev เดียวกับที่ `Cargo.toml` pin
  - `scripts/release/setup-secrets.sh` — wizard ตั้ง secret ของ workflow
