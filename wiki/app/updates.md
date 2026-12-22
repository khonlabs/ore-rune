---
sources:
  - crates/ore-update/src
  - apps/desktop/src/app/updates.rs
  - features/settings/src/updates.rs
---

# อัปเดต Ore (`ore-update`, `settings/updates`, `app/updates`)

ใช้ updater ของ Rune เอง (`rune-update`) แบบที่ opencode ใช้: lifecycle (ดู → ดาวน์โหลด → เช็ก → พร้อม → ใส่ → เปิดใหม่) เป็น state
machine ของ `rune_update::machine` ทำงานบน worker ของมัน; Ore แค่ตั้งค่า, วาดสถานะ และทำสิ่งที่ updater ฝากหน้าต่างไว้ (quit เพื่อ
อัปเดต, บอกเมื่อใส่ไม่ได้)

- **feed** — `https://updates.khonlabs.com/ore/stable/latest.json` (`schema: 1`, app `ore`, artifact `desktop`, channel `stable`;
  repo `khonlabs/updates`, ไฟล์ดาวน์โหลดอยู่ที่ GitHub release ของ ore-rune): ทุก target มี Ed25519 signature ของ key Khon Labs
  (`ore_update::PUBLIC_KEYS`, `SignatureMode::Required`) และ `sequence` ห้ามถอย (`enforce_monotonic_sequence`); secret half คือ
  `ORE_UPDATE_SIGNING_KEY` ของ workflow (เก็บ offline ด้วย), เปลี่ยน key = ใส่ key ใหม่ข้าง key เดิมก่อน แล้วค่อยถอด key เดิม
  เมื่อไม่มี copy ที่เชื่อแค่ key เดิมเหลือแล้ว. targets: `darwin-aarch64` (zip ของ Ore.app, แตกด้วย
  ditto), `macos-arm64-dmg` (ดาวน์โหลดเองเมื่อ app แทนตัวเองไม่ได้), `windows-x64` (zip: `ore.exe` + notices), `windows-x64-setup`,
  `linux-x64-appimage`. `release.json` เดิมยังเขียนต่อเป็นสะพานให้ copy ก่อนย้ายมา `rune-update`
- **`ore-update`** — แค่ config ของ Ore: `Copy` (bundle id, version, folder `Updates/` ใน cache) → `UpdaterConfig` (ดูครั้งแรก 10 s
  แล้วทุก 1 ชม., ใส่ตอน quit, ไม่ใส่เองตอนพร้อม), `TrustPolicy` (Apple/Windows publisher ยัง `Disabled` เพราะ release ยังไม่ sign),
  store ไฟล์ `Updates/updater.json`; `platform` สร้างตาม OS บน worker: `MacPlatform` (สลับ Ore.app ทั้ง bundle หลังเช็ก
  codesign + bundle id + version), `Linux` (AppImage), `windows::platform`; `run_if_asked` ต้นสุดของ `run()` ส่ง process ให้ helper
  ของ Rune (`--apply-update`, Windows: `--install-windows` / `--uninstall` ด้วย)
- **Windows** — ติดตั้งด้วย installer ของ Rune เอง (`rune bundle --format win-setup`: `setup.exe` = `ore.exe` + overlay ของ release,
  feature `win-install`): `%LOCALAPPDATA%\Programs\Ore`, `install.json`, entry `com.khonlabs.ore` ใน Apps (= AUMID ของ notification),
  `ore.exe --uninstall`; อัปเดตสลับทั้ง folder. Ore ทำเองอีกสองอย่าง (`ore-update/src/windows.rs`): copy ที่ Inno Setup เคยติดตั้ง
  ถูกรับมา (register แบบ installer ของ Rune, ลบ entry `{ACF9B1AC-…}_is1` และ `unins000.*`) ก่อน swap ครั้งแรกจะทิ้ง uninstaller;
  และลงทะเบียน Ore เป็นแอปเมลใน Default apps (`Ore.mailto`, `Capabilities`, `RegisteredApplications`) ทุกครั้งที่รันจาก install,
  ลบออกตอน `--uninstall`
- **`Updates` (features/settings)** — ไม่ใช่ state machine แล้ว: ข้อมูลที่ app ฉายมาให้วาด `Phase` = Idle(Last) / Checking /
  Downloading { version, done } / Ready / Installing / Installed / Download; `Last` = Unknown / Latest / Failed. แถวมี progress bar
  (`rune_kit::Progress`, สูง 4 pt สี `bg_accent`, sweep เมื่อยังไม่รู้ขนาด) ระหว่างดาวน์โหลดพร้อม %; `Updates::offer` → `UpdatesOffer`
  (`Check`, `Wait`, `Restart`, `Installing`, `Download`) ที่เดียวที่แถว ปุ่มท้าย sidebar และเมนู Ore อ่าน; Restart to Update และ
  Download เรียก `SettingsHost::install_update` เหมือนกัน (updater รู้ว่าต้องใส่หรือเปิดลิงก์ดาวน์โหลด)
  - **ปุ่มท้าย sidebar (`settings::update_button`)** — แสดงเฉพาะเมื่อมีตัวใหม่รอผู้ใช้: Restart to Update, Installing Update…
    (Loader), Download Update; ระหว่างดูหรือดาวน์โหลดไม่มีอะไร; tooltip คือประโยคเดียวกับแถว; GhostMuted
  - **เมนู Ore (`Action::Updates`)** — Restart to Update เมื่อ `Restart` ไม่งั้น Check for Updates… ซึ่งเปิด Settings › General แล้วดูทันที
- **`Updating` (app/updates)** — ถือ `UpdaterService`; `phase(snapshot, last)` ฉาย `View` เป็น `Phase` (Starting/Disabled → ไม่มีแถว;
  Error ที่ผู้ใช้ไม่ได้ขอ → แสดง `last` เดิม เช่นตอน offline); ticket ของ Check Now (`asked`) และของ install (`taking`): คำตอบ
  error ของ look ที่ขอ → `Last::Failed`, install ล้ม → `tx.cancel_quit()` + `Notice::Problem`; `take_handoff_quit` →
  `fast_exit_hide_after_last(true)` แล้ว `tx.relaunch()` (หรือ `quit`); quit ขอผ่าน `AppHandle::request_quit_then(QuitReason::Update)`
  (`quit_for_update`); ตอนปิด (`App::close`) `quitting()` + `finish_quit()` ให้ของที่ Ready เข้าที่ก่อน process จบ (Rune จบแบบ
  fast exit ไม่ drop state); ระหว่างแถวอยู่ตรงหน้าและดาวน์โหลดอยู่ wake ทุก 0.25 s (`PROGRESS_DUE`) ให้ bar เดิน (updater ปลุก
  หน้าต่างทุก step เฉพาะตอนผู้ใช้กด Check Now); headless ไม่แตะ feed: scene `settings-updates` และ `update-ready` ใช้ `Demo`
  (`Platform` ที่ดาวน์โหลดเป็นขั้น ๆ แล้วใส่ได้). Windows: `run()` เรียก `rune::single_instance` ก่อนเปิดหน้าต่าง และ
  `set_app_icon_resource(1)`; release ไม่มี console window
- **release (`.github/workflows/release.yml`)** — workflow เดียวของ repo: push เข้า main เป็น release ตาม Conventional Commits ตั้งแต่ tag `v<version>`
  ล่าสุด: `feat:` ขึ้น minor, `fix:` ขึ้น patch, `type!:` หรือ `BREAKING CHANGE:` ขึ้น major, อย่างอื่นไม่ release; ตั้ง version ตอน build ด้วย
  `scripts/release/set-version.sh` (ไม่ commit); notes = `ReleaseNotes/<version>.html` ถ้ามี ไม่งั้นชื่อ `feat:`/`fix:` ตั้งแต่ tag ก่อน;
  publish สร้าง tag และ GitHub Release ให้; หรือ Run workflow + publish;
  pull request ที่แก้ release ลองด้วย profile `release-quick` และไม่ publish; ไม่มี secret ของการ sign → Mac sign แบบ ad hoc
  (ตอนนี้ release แบบนี้: macOS ถามก่อนเปิดครั้งแรก และ keychain ถามใหม่หลังอัปเดตเพราะ ad hoc signature เปลี่ยนทุก build)
  - `scripts/release/macos.sh` (runner `macos-15`) — build `aarch64-apple-darwin` (macOS 13+), ประกอบ `Ore.app` จาก
    `apps/desktop/bundle/`, sign แบบ ad hoc (`UNSIGNED=1`) หรือด้วย Developer ID ที่หมดอายุช้าสุด (hardened runtime; CI import
    .p12 ลง keychain ชั่วคราว) และ
    เช็กกับ requirement เดียวกับ updater, notarize (API key, Apple ID หรือ keychain profile) + staple app, zip ให้ updater,
    DMG (create-dmg, `scripts/dmg/`), notarize + staple DMG
  - `scripts/release/windows.sh` (runner `windows-2022`, Git Bash) — build `x86_64-pc-windows-msvc`, zip ของ `ore.exe` ให้
    updater, installer ของ Rune (`rune bundle --format win-setup`, ต้องมี marker `RNWININSTALL_V1` ใน `ore.exe`); ยังไม่ sign; C runtime อยู่ใน `ore.exe` เอง (`+crt-static` ใน
    `.cargo/config.toml`) จึงไม่ต้องมี Visual C++ Redistributable
  - ทุก run ลองติดตั้งจริงบน runner: Mac เปิด DMG, copy Ore.app ออกมาเช็ก signature, arm64, library, zip ของ updater;
    Windows ติดตั้งแบบ silent, เช็ก folder, Start menu, `mailto:`, ไม่พึ่ง VCRUNTIME140, ลองเปิด, แล้วถอนการติดตั้ง
  - ไฟล์ของ release อยู่ใน GitHub release `v<version>` ของ ore-rune (workflow สร้างก่อน) ไม่อยู่ใน repo updates
  - `scripts/release/publish.sh` — ไม่รับ build ที่ quick, หน้าที่มีแล้ว, หรือ version ที่ไม่ใหม่กว่า feed; เขียนหน้า notes ลง
    `updates/public/ore/releases/` พร้อมลิงก์ดาวน์โหลดไปที่ asset ของ GitHub release แล้วเขียน `release.json` (url ของ zip/AppImage ก็ชี้
    ไปที่ asset) และ `stable/latest.json` ที่ `rune-update-sign` sign ด้วย secret `ORE_UPDATE_SIGNING_KEY` เป็นอย่างสุดท้าย
    (ไม่มี key ไม่ publish) และลบหน้าของ release ก่อน — feed เก็บแค่ release ล่าสุด; ไม่วางข้าง `appcast.xml` ของ Ore (Swift)
    เพราะ `generate_appcast` เอาทุก archive ใน folder นั้นไปเสนอให้ copy ของ Swift; workflow commit + push repo updates (deploy key)
  - ไฟล์เกิน 100 MiB ไม่ปล่อย
