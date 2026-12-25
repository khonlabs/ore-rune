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
- **ดาวน์โหลดเฉพาะที่เปลี่ยน** — target ของ Mac และ Windows มี `patches` จาก release ก่อนหน้าไม่กี่ตัว แต่ละอัน sign ด้วย key เดียวกัน. updater
  ของ Rune เลือกอันที่เริ่มจากตัวที่รันอยู่ ประกอบตัวใหม่จากไฟล์ที่ติดตั้งอยู่แล้ว (Ore.app หรือ folder ของ `ore.exe`) และเช็ก SHA-256 ของทุกไฟล์ที่ได้.
  ไม่มีอันที่ตรง, ไฟล์ในเครื่องไม่เหมือนตอน release หรือประกอบไม่สำเร็จ = ดาวน์โหลด zip ทั้งไฟล์เหมือนเดิม โดยผู้ใช้ไม่ต้องทำอะไร (แถบความคืบหน้า
  เริ่มนับใหม่ เพราะนับตามไฟล์ที่กำลังดาวน์โหลดจริง)
  - รู้ว่าตัวที่รันอยู่คือตัวไหนได้สองทาง: SHA-256 ของ zip ที่ updater เคยใส่เอง (จำไว้ใน `updater.json`) หรือ `from_version`. copy ที่ติดตั้งจาก DMG หรือ
    `setup.exe` แล้วยังไม่เคยอัปเดตมีแต่ทางหลัง. `from_version` ไม่อยู่ในสิ่งที่ sign แต่ผิดแล้วเสียแค่ดาวน์โหลดทั้งไฟล์ เพราะ patch บอกในตัวว่าใช้กับอะไร
  - Linux ดาวน์โหลด AppImage ทั้งไฟล์ทุกครั้ง: ทำไม และตัวเลขของทุกระบบอยู่ที่ [ขนาดของแอป](../tooling/size.md); patch ทำขึ้นอย่างไรอยู่ที่ [Release](../tooling/release.md)
- **`ore-update`** — แค่ config ของ Ore: `BUNDLE_ID`, `Copy` (version, folder `Updates/` ใน cache) → `UpdaterConfig` (ดูครั้งแรก 10 s
  แล้วทุก 1 ชม., ใส่ตอน quit, ไม่ใส่เองตอนพร้อม), `TrustPolicy` (Apple/Windows publisher ยัง `Disabled`: ของ Windows ยังไม่ sign; ของ Mac sign แล้ว แต่ updater ยังไม่เช็กว่าเป็นทีม Khon Labs),
  store ไฟล์ `Updates/updater.json`; `platform` สร้างตาม OS บน worker: `MacPlatform` (สลับ Ore.app ทั้ง bundle หลังเช็ก
  codesign + bundle id + version), `Linux` (AppImage), `windows::platform`; `run_if_asked` ต้นสุดของ `run()` ส่ง process ให้ helper
  ของ Rune (`--apply-update`, Windows: `--uninstall` ด้วย)
- **ตัวใหม่ต้องบอกชื่อตัวเองก่อนเข้าที่** — updater ของตัวเก่าเปิดตัวที่เพิ่งดาวน์โหลดขึ้นมาถาม ขณะตัวเก่ายังเปิดอยู่และโดยไม่มีหน้าจอให้
  (Linux ถอด `DISPLAY` และ `WAYLAND_DISPLAY` ออก): `--version` ต้องได้ `ore <version> (stable)` ตรงทุกตัวอักษรแล้วจบด้วย 0. Linux
  ถามทุกครั้ง, Windows ถามเมื่อมาจาก patch; ไม่ได้คำตอบนี้ = ทิ้งที่ดาวน์โหลดมา แล้วดาวน์โหลดใหม่ทุกชั่วโมง. Mac เปิดด้วย `--stage-warm`
  ไม่ถามอะไร แต่ฆ่าทิ้งถ้าไม่จบเอง. จึงต้องตอบก่อน `only_instance()` และก่อนแตะเมล: `Copy::banner` คือคำตอบ,
  `app::warm_if_asked` ให้ Rune เตรียม font กับ shader ให้การเปิดครั้งแรกไปด้วย (ไม่เกิน 3 วินาที). **ตัวที่ตอบคือตัวใหม่** คำตอบที่ผิดใน
  release หนึ่งจึงปิดทางอัปเดตของทุก copy ที่ออกไปก่อนหน้า workflow จึงถามแบบเดียวกันก่อน publish
- **Windows** — ติดตั้งด้วย installer ของ Rune เอง (feature `win-install`) ใน `setup.exe` ซึ่งเป็นโปรแกรมเล็กของมันเอง (`apps/setup`)
  ที่มี zip ของ release ต่อท้าย (overlay `RNWINSETUP_V1`) — zip เดียวกับที่ updater ดาวน์โหลด. ชื่อ, id และผู้ผลิตอยู่ที่เดียวคือ
  `ore_update::setup::product` ที่ทั้งการติดตั้ง อัปเดต และถอนใช้: `%LOCALAPPDATA%\Programs\Ore`, `install.json`, entry
  `com.khonlabs.ore` ใน Apps (= AUMID ของ notification), `ore.exe --uninstall`; อัปเดตสลับทั้ง folder.
  Ore ทำเองอีกสองอย่าง (`ore-update/src/windows.rs`): copy ที่ Inno Setup เคยติดตั้ง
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
  error ของ look ที่ขอ → `Last::Failed`, install ล้ม → `App::stay` + `Notice::Problem`;
  ผู้ใช้เลือก Don’t Quit หรือมีเมลที่ต้องให้เขาดูก่อน → ticket ถูกวางโดยไม่บอกว่าอัปเดตล้ม (`leave_update`): เขารู้อยู่แล้ว และปุ่มยังอยู่; `take_handoff_quit` →
  `fast_exit_hide_after_last(true)` แล้ว `tx.relaunch()` (หรือ `quit`); quit ขอผ่าน `AppHandle::request_quit_then(QuitReason::Update)`
  (`quit_for_update`); ตอนปิด (`App::close`) `quitting()` + `finish_quit()` ให้ของที่ Ready เข้าที่ก่อน process จบ (Rune จบแบบ
  fast exit ไม่ drop state); ระหว่างแถวอยู่ตรงหน้าและดาวน์โหลดอยู่ wake ทุก 0.25 s (`progress_due`) ให้ bar เดิน (updater ปลุก
  หน้าต่างทุก step เฉพาะตอนผู้ใช้กด Check Now); headless ไม่แตะ feed: scene `settings-updates` และ `update-ready` ใช้ `Demo`
  (`Platform` ที่ดาวน์โหลดเป็นขั้น ๆ แล้วใส่ได้). Windows: `set_app_icon_resource(1)`; release ไม่มี console window.
  Linux: Ore ที่ update เปิดขึ้นมาแทนรอตัวเก่าจบใน `rune::single_instance` ซึ่ง `run()` เรียกก่อนแตะเมล (ดู
  [เมลบน disk](../storage/database.md))
