---
sources:
  - crates/ore-core/src/filename.rs
  - crates/ore-core/src/file_risk.rs
  - features/reader/src/files.rs
  - features/reader/src/menu.rs
  - apps/desktop/src/app/files.rs
---

# ไฟล์แนบ (`reader/files`, `app/files`)

bytes ของไฟล์อยู่ในตาราง `file` ของ mail file (หรือใน save ที่ยังไม่ได้เขียน) ซึ่งมีแต่ disk thread ที่อ่าน: เปิดหรือบันทึก
จึงเริ่มด้วย disk thread เขียนไฟล์ออกมาก่อนเสมอ

- **ชื่อบน disk** — `Attachment::file_name(Platform)` (`filename::on_disk`): ชื่อที่ clean แล้ว, ไม่มีชื่อ → "attachment",
  บน Windows แทนตัวที่ file system ไม่รับ (`<>"|?*`) ด้วย `-` และใส่ `_` หน้าชื่อ device (`CON`, `nul.txt`); สิ่งที่แสดง,
  การประเมินความเสี่ยง และไฟล์ที่เขียนใช้ชื่อเดียวกันนี้ เพราะนามสกุลของมันคือสิ่งที่ระบบใช้เลือก app ที่เปิด
- **`Transfers`** (`app/files.rs`) — state machine ต่อการเปิด/บันทึก/พิมพ์หนึ่งครั้ง (`TransferId`; การพิมพ์คือการเปิดหน้า
  ของ printout ที่ disk เขียน, `Effect::Print`):
  `step(&mut Transfers, Event) -> Effect`
  - เปิด: `Opening { copy }` → disk เขียน `<cache>/Files/Opened/<message>-<part>/<ชื่อ>` → `Effect::Open` →
    `tx.open_path`; เปิดซ้ำระหว่างกำลังเปิดไม่ทำอะไร, เปิดอีกครั้งเขียนทับ copy เดิม (ไฟล์หนึ่งมี copy เดียว)
  - บันทึก: ถามที่ก่อน (`tx.save_file`, เริ่มที่ Downloads, dialog ถามเรื่องเขียนทับเอง) → `Writing` → disk เขียน
    `<cache>/Files/Saving/<id>` → `Moving` → thread ของมันเอง (`rune::task::spawn`) ย้ายไปที่ที่เลือก: rename ใน disk
    เดียวกัน, copy เมื่อข้าม disk — share ที่ช้าหรือค้างจึงไม่ถ่วง thread ที่เก็บเมล; บันทึกไฟล์เดียวกันสองที่คือสองครั้ง
  - ผิดพลาด (ไม่มีไฟล์ในเครื่อง, เขียนไม่ได้, ไม่มี folder ของผู้ใช้) → `Effect::Tell` เป็น notice "Couldn’t open/save “ชื่อ”: …"
- **เขียนทั้งก้อนหรือไม่เขียนเลย** (`files/write.rs`) — ไฟล์ใหม่ (`.ore-*.part`, permission ตาม umask แบบไฟล์ทั่วไป)
  ข้างปลายทางแล้ว rename ทับ: app ที่เปิด copy เดิมอยู่ยังเห็นของเดิม และไม่มีไฟล์ครึ่ง ๆ
- **mark ของระบบ** (`files/quarantine.rs`) — ทุกไฟล์ที่เขียนติด mark ว่ามาจากที่อื่น: `com.apple.quarantine` บน macOS
  (Gatekeeper ถามก่อน app/script จากไฟล์นี้ run), Mark of the Web (`Zone.Identifier`, zone 3) บน Windows; Linux ไม่มี;
  disk ที่เก็บ mark ไม่ได้ก็ยังเก็บไฟล์ได้
- **ล้างตอนเริ่ม** — `Disk::empty` เป็น job แรกหลังเปิด: ลบ `Opened` และ `Saving` ที่ run ก่อนเขียนไว้ ก่อนเขียนอะไรใหม่
  (copy มีไว้ดู ไฟล์ที่จะเก็บต้อง Save…)

## ไฟล์ใต้ข้อความ (`reader/files`)

การ์ดของ thread และ bubble ของ [chat](chat.md) ใช้ `files::view` ตัวเดียวกัน ต่างกันแค่ `Room`

- **tile ต่อไฟล์** — ชนิด (`file_tile`) · ชื่อ · ขนาด · ปุ่ม Save. กว้าง 240 pt และแคบลงตามที่ที่มี (สองใบต่อแถวในการ์ดของหน้าต่าง
  ขนาดเริ่มต้น, หนึ่งใบใน bubble) จึงไม่มีอะไรล้นออกนอกการ์ด. ชื่อยาวตัด**กลาง** (`truncate_middle`, tooltip บอกเต็ม): ต้นชื่อ ฉบับที่
  และนามสกุลอยู่ครบ เพราะนามสกุลคือสิ่งที่บอกว่าเปิดแล้วอะไรจะเกิด; ชื่อที่การ clean เปลี่ยน tooltip บอกชื่อตามที่ส่งมา. ตัวอักษรและ
  tile โตตาม `TextScale` เหมือนเนื้อเมล เพราะชื่อไฟล์เป็นสิ่งที่ข้อความบอก
- **กด tile = เปิด, ปุ่ม = บันทึก** — สองปุ่มเป็นพี่น้องกันใน tree (Save วางทับท้าย tile) ไม่ใช่ปุ่มในปุ่ม ซึ่ง assistive technology เห็นเป็นอันเดียว.
  คีย์ถึงทั้งสองด้วย Tab: Space หรือ Return เปิดไฟล์ (`press_on_return` แบบรายการไฟล์ของระบบ), Menu key หรือ ⇧F10 เปิดเมนู ซึ่งคืน focus
  ให้ tile เมื่อปิด. เมนูมี Open, Save…, Save All… (เมื่อมีหลายไฟล์) และ Add to Assistant เมื่อผู้ช่วยอ่านไฟล์ชนิดนั้นได้ (ดู
  [แชตกับผู้ช่วย](../app/assistant-chat.md))
- **ที่กำลังทำ** (`FileState`) — "Opening…" / "Saving…" แทนขนาด และ `Loader` แทน glyph ของปุ่ม เมื่อนานถึง `WORK_SHOWS_AFTER` (0.5 s):
  ไฟล์ที่อยู่ในเครื่องแล้วเปิดเสร็จก่อนนั้น จึงไม่มีอะไรกระพริบ. label ของ tile บอกทันที
- **หลายไฟล์** — บรรทัดหัวนับและรวมขนาด พร้อม Save All… (`ReaderHost::save_files`). เกิน `Room::most` (การ์ด 12, bubble 6) แสดง
  `first` แรก (8, 4) + "Show N More" ข้อความถัดไปจึงไม่ถูกดันไปไกล; ที่กางไว้ลืมเมื่อออกจาก conversation (`Reader::all_files`)
- **ยังไม่รู้ว่าไฟล์อะไร** — list ของ Microsoft Graph บอกแค่ `hasAttachments` (`Attachments::Unlisted { files: true }`) จนกว่าจะอ่านทั้งฉบับ:
  ที่ที่ไฟล์จะอยู่มี tile เดียว "Files" บอกว่ามากับข้อความ, ดาวน์โหลดไม่สำเร็จ หรือไม่อยู่ในเครื่อง ตาม `Reading` ของข้อความ — ไม่อย่างนั้น
  ข้อความที่ดาวน์โหลดไม่ได้จะไม่บอกเลยว่ามีไฟล์
- **ไฟล์เสี่ยง** (`files/opening`) — ที่ `file_risk::assess` บอกว่า run code, ไม่ใช่ชนิดที่ผู้ส่งบอก หรือเปิดเป็นหน้าเว็บ ขึ้น dialog บอกเหตุผลก่อน:
  Cancel เป็น default, เปิดได้ด้วย Open Anyway เท่านั้น
- **รูปที่แสดงในหน้า** — รูปที่ข้อความแนบมาเพื่อแสดงในเนื้อเมล (`Attachment::inline`) ไม่มี tile แต่เป็นไฟล์เหมือนกัน: secondary press บนรูป
  เปิดเมนูของข้อความนั้นที่ขึ้นต้นด้วย Open Picture และ Save Picture… (`menu::open_on_message`) ทั้งในหน้าที่วาดและใน
  [Original Layout](original-layout.md) โดย `Message::pictured` หา part จาก content id. รูปที่ใหญ่กว่า icon หยุดคีย์ Tab ได้ (Menu key
  เปิดเมนู) ส่วน icon กับ spacer ที่หน้าใช้จัดวางไม่หยุด. รูปจากเว็บหรือที่เขียนไว้ในหน้าเอง (`data:`) ไม่ใช่ part ของข้อความ จึงไม่มีสองรายการนี้
