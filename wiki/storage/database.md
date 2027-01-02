---
sources:
  - crates/ore-store/src
  - apps/desktop/src/app/disk.rs
  - crates/ore-core/src/store/journal.rs
---

# เมลบน disk (`ore-store`, `app/disk`)

memory ถือสิ่งที่หน้าต่างวาด (account, mailbox, header ของเมล); disk ถือ fact ทั้งหมดรวม body. ส่วนที่คำนวณได้
(conversation, list ของแต่ละ mailbox) คำนวณใหม่ตอนโหลด ไม่เก็บ จึงไม่มีทางค้าง

- **`MailStore` จด journal** — id ของ record ที่เปลี่ยน + body และไฟล์แนบที่เพิ่งมา (`set_body`, `set_file`) หรือที่ต้องลืม;
  `take_changes()` อ่านแต่ละ record ตามที่เป็น *ตอนนี้* เป็น `Changes` (เมลที่ read, flag แล้ว archive ใน frame เดียว
  เขียนครั้งเดียว); store ไม่เก็บ body หรือ bytes ของไฟล์เอง
- **`ore_store::Database`** — SQLite ไฟล์เดียว (WAL, `synchronous=normal`, foreign keys, `secure_delete`: แถวที่ลบและ page
  ที่ว่างถูกเขียนทับด้วยศูนย์; `normal` ไม่รอ disk ทุก commit ไฟดับจึงเสีย commit ท้าย ๆ ได้ แต่ save ที่มีอะไรของ outbox (ฉบับที่กำลังไป เพิ่งไป หรือยังมีของต้องทำบน server) ใช้
  `full` และ `fullfsync`: ที่หายไปทำให้[เมลที่ไปแล้วถูกส่งซ้ำหรือถูกสงสัย](../writing/outbox-phases.md)): `save(&Changes)` ใน
  transaction เดียว (record update ที่เดิม ไม่ลบแล้วสร้างใหม่ — body และการ file ไม่หาย; เมลที่ถูกลบออกก่อน เมลที่ใหม่เข้าทีหลัง:
  draft ที่ถูก file ใหม่ใน save เดียวกันจึงไม่ชนกับแถวเดิมของมัน; account ที่ถูกลบออกหลังสุด: draft ที่ย้ายออกจากมันแล้วไม่ไปกับมัน),
  `load()` ให้ `MailStore` เลย: `MailStore::restore` รับทีละฉบับขณะที่อ่านจากไฟล์ (ตารางที่เป็นของเมล เช่น `filed`, `address`, อ่านคู่ไปตามลำดับ id เดียวกัน; แถวที่ไม่มีเมลเป็นเจ้าของ = ไฟล์เสีย)
  เมลหลายปีจึงไม่เคยอยู่ใน memory สองชุด แล้วค่อยเรียงทุก list ครั้งเดียวตอนท้าย. อ่านและสร้างบน thread เดียว:
  ให้อีก thread สร้างขณะที่อ่านไม่เร็วขึ้น (50,000 ฉบับบน Linux 413 → 442 ms) แต่ใช้ CPU เกือบสองเท่า เพราะที่ที่ thread หนึ่งจองแล้วอีก thread คืนทำให้ทั้งสองรอกันที่ allocator. `body(id)` อ่านทีละ body. ไฟล์ของ draft ที่ bytes หายไปถูกละไว้ตอน `load` (Ore
  เปิดได้ draft เปิดได้) แล้ว `restore` list ไฟล์ที่เหลือใหม่ตามที่มันอยู่ตอนนี้ (`list_files_left`) เพราะไฟล์ของ draft หากันด้วยลำดับ
  - save ต้องไม่ช้าลงตามขนาดของเมลที่มี (sync ครั้งแรกคือ save ยาวครั้งเดียว; วัดด้วย test `speed` ของ `ore-store`) ซึ่งขึ้นกับสี่อย่าง:
    - record หนึ่งมาทั้งก้อนไม่ว่าอะไรของมันเปลี่ยน แต่ `rows::put` / `put_list` เขียนเฉพาะแถวที่ไม่เหมือนในไฟล์: เมลที่แค่อ่านแล้วแตะแถวเดียว.
      เมลที่ใหม่ต่อไฟล์ยังไม่มีอะไรห้อยกับมัน จึงมีแต่ใส่ลงไป ไม่หาและไม่ลบ (`rows::Record`)
    - search ถูก index ท้าย save ครั้งเดียว (`search::read_anew`): ก่อน statement ที่ย้อนตัวเองได้แต่ละอัน SQLite ให้ FTS5 เขียนสิ่งที่สะสมไว้ลงไฟล์ ถ้าสลับกัน
      จะได้ segment ละเมลแล้วต้อง merge ทีหลัง
    - SQL ถูกเขียนครั้งเดียวต่อ save: เมลทุกฉบับใช้ statement ชุดเดียวกันที่ทำไว้ตอนฉบับแรก (`rows::Ready`) ไม่ต่อข้อความใหม่แล้วหาใน cache ด้วยข้อความนั้นทุกแถว
      ซึ่งเป็นงานหนึ่งในห้าของ save
    - และถูก parse ครั้งเดียวตลอดที่ไฟล์เปิดอยู่: cache ของ rusqlite ต้องใหญ่กว่าจำนวน statement ที่มี (`STATEMENTS`; default 16 น้อยกว่าที่เมลฉบับเดียวใช้) และเปิด
      `ENABLE_QPSG` ไม่อย่างนั้น SQLite ที่ build แบบ `STAT4` parse ใหม่ทุกครั้งที่ค่าใน `WHERE` เปลี่ยน
  - ไฟล์แนบ: ตาราง `file` (message, part → BLOB) เป็นที่เดียวที่ bytes อยู่ ไม่ว่ามากับเมลทั้งฉบับ (ore-mime
    `Content::files`) หรือ provider ดึงทีละ part ภายหลัง; อ่านออกด้วย incremental blob I/O
    ทั้งสองทาง: `write_file` เขียนออกทีละช่วง ไฟล์ใหญ่จึงไม่เคยอยู่ใน memory ทั้งก้อน, `file` (ไฟล์ที่ไปกับ draft หรือที่หน้าจอแสดง)
    อ่านลง `Arc` ที่มันจะอยู่เลย memory จึงไม่เคยถือมันสองชุด; ลบเมล → ไฟล์ไปด้วย (`ON DELETE CASCADE`)
  - แต่ละตารางเก็บอะไรและทำไม: [schema ของไฟล์เมล](schema.md)
  - `scrub()` (ไม่ใช้ `VACUUM`: มันต้องการที่ว่างเท่าไฟล์และถือ write ไว้นาน) — ร่องรอยที่ `secure_delete` ไม่ถึง: FTS5 `optimize` ของ `search_words` และ `search_thai` (index เก็บคำของแถวที่ลบ
    ไว้จนรวม segment) แล้ว `wal_checkpoint(TRUNCATE)` (WAL เก็บภาพของ page ก่อนลบ); มีโปรแกรมอื่นอ่านไฟล์อยู่ (checkpoint ไม่ครบ)
    → `SQLITE_BUSY` ไม่ใช่สำเร็จแบบเงียบ ๆ. scrub ที่ค้างอยู่ในไฟล์ (V15 `scrub_due`, แถวเดียวหรือไม่มี): save ที่ลบ account เขียน
    ใน transaction เดียวกัน, scrub ที่จบเอาออก — ล้มหรือถูกปิด Ore ตัดกลางทางก็ยังค้างเมื่อเปิดไฟล์ครั้งหน้า (`scrub_due()`)
  - **ใครอ่านได้ (`private.rs`)** — ไฟล์เมลเป็น `0600` ใน folder `0700` ที่ Ore สร้าง: home บน Linux หลายที่เปิดให้ทุกคนในเครื่องอ่าน และ SQLite สร้าง
    ไฟล์ตาม umask. สร้างไฟล์ว่างก่อน SQLite เปิด เพราะ `-wal`/`-shm` ได้สิทธิ์ตามไฟล์หลัก; ไฟล์จาก Ore ก่อนหน้านี้ถูกปรับเมื่อเปิด.
    ห้ามเปิดแล้วปิดไฟล์นี้เองใน process ที่ SQLite เปิดมันอยู่: POSIX ปล่อย lock ทั้งหมดของ process เมื่อ fd ใดของไฟล์ถูกปิด
- **disk thread** (`app/disk.rs` คือฝั่งหน้าต่าง, `disk/keeper.rs` ฝั่ง thread) — `rune::task::serve` ทำ job ทีละอันตามลำดับที่ส่ง (Open → Tidy → Save → Body
  → WriteFile → Close): body และไฟล์ที่ขอหลัง save จึงเจอเสมอ; logo (`RecallLogo` / `KeepLogo` / `ClearLogos`) ใช้ queue
  เดียวกัน
  - `App::poll` ทุก frame: รับผลจาก disk → ส่ง `take_changes()` ของ `MailStore` และ `CalendarStore` ไป save ใน job
    เดียว (`Save(Changes, CalendarChanges)`, ไม่ส่งถ้าว่างทั้งคู่; เขียนคนละ transaction) → ค่อยขอ body (หลัง save ใน queue)
  - save ที่ fail (disk เต็ม) ถูกเก็บไว้ใน thread แล้ว merge กับ save ถัดไป (record ที่ใหม่กว่าทับ: `Changes::merge`,
    `CalendarChanges::merge`), ลองอีกทุก `SAVE_AGAIN` (30 s) แม้ไม่มีอะไรเปลี่ยน และอีกครั้งตอน `Close`; ระหว่างนั้น body อ่านจากที่
    ยังไม่ได้เขียน; บอกผู้ใช้ครั้งเดียวตอนเริ่ม fail (`notice`). เมลที่กำลังจะส่ง[รอจนเขียนได้](../writing/sending.md).
    เขียนได้อีกครั้งเมื่อไร thread ตอบ `Done::SavedAgain`: หน้าต่างจึงรู้เสมอว่ามีของที่ disk ยังไม่มี (`Disk::keeps`). [ก่อนออก](../app/quitting.md)หน้าต่างถามตรง ๆ (`Disk::ask`): thread ลองเขียนที่ค้างอีกครั้งแล้วตอบว่ามีครบทุกอย่างที่ส่งมาก่อนคำถามไหม
  - thread ที่หยุดเพราะ bug ของ Ore ตอบ `Done::Failed` ก่อนไป หน้าต่างจึงรู้ทันที ไม่ใช่ตอนส่ง job ถัดไป
  - save ที่ลบ account → `Database::scrub` หลัง save ทั้งสองสำเร็จ; ไฟล์บอกว่ายังค้าง (`scrub_due`) จึงลองอีกครั้งตอน `Close`
    และหลังเปิดไฟล์ครั้งหน้า (หลังส่งเมลให้หน้าต่างแล้ว) — ไม่ได้ก็เงียบ: account และเมลของมันหายจากหน้าต่างแล้ว ที่เหลือคือร่องรอย
    ที่ครั้งถัดไปล้าง
  - เปิดไฟล์โหลดปฏิทินต่อจากเมล (`Done::Loaded(Loaded { mail, calendars, calendars_unread })`): แถวปฏิทินที่อ่านไม่ได้ถูกทิ้งเฉพาะแถวนั้น
    (ดู [Schema](schema.md)), เมลเปิดตามปกติ และผู้ใช้ได้ notice ซึ่งบอกว่าการแก้ event ที่ยังไม่ได้ส่งหายไปกี่อัน ถ้าหาย
  - `on_quit` / `on_close` → `App::close`: ส่ง draft ที่เปิดอยู่ไป save ก่อนรอ server ใด ๆ (ถูกบังคับปิดระหว่างรอก็ไม่เสียสิ่งที่พิมพ์)
    แล้ว save สิ่งที่ server ตอบและรอไฟล์ปิดไม่เกิน 5 s — UI thread รอ disk แค่ตรงนี้และตอน[ถามก่อนออก](../app/quitting.md)ชั่วครู่. ก่อนหน้านั้น
    `on_quit_request` → `App::may_quit` ถามและรอสิ่งที่ยังไม่เสร็จ (ดู [ออกจาก Ore](../app/quitting.md))
- **เปิดเมล** — หน้าต่างเปิดด้วย `Mail::Opening` (store ว่าง, หน้าต่างว่างไว้แทนที่จะบอกว่าไม่มีเมล); disk thread เปิดไฟล์
  `AppDirs::new("com.khonlabs.ore").data()/Mail.sqlite`, โหลดแล้วส่ง store มา → `Mail::Open`;
  เปิดไม่ได้ → `Mail::Unopened { path, why }` แสดงเหตุผลแทนเมล โดยไม่แตะไฟล์ (เก็บเมลไม่ได้เลย เช่นไม่มี data folder
  หรือ thread หยุด → `Mail::Failed(why)` ซึ่งไม่มีอะไรให้ทำต่อ)
- **เปิดไม่ได้แล้วทำอะไรได้** — `app/mail.rs`: `step(&mut Mail, MailEvent) -> MailEffect`; ผู้ใช้เลือกได้เฉพาะตอน
  `Unopened` และไฟล์ไม่เปลี่ยนจนกว่าเขาจะขอ:
  - Show in Finder/Explorer/Folder → `tx.reveal_path`
  - Try Again → `Opening` + `MailEffect::Open(path)` → `Disk::open` (สิ่งที่ขวางอาจหายไปแล้ว)
  - Start Over… → `ConfirmingStartOver` (dialog; Cancel เป็น default, Escape = เก็บไฟล์) → ยืนยัน →
    `MailEffect::StartOver(path)` → `Disk::start_over(path, stamp)`: `Database::set_aside` ย้ายไฟล์ + `-wal`/`-shm`/
    `-journal` ไป `Backups/Mail <yyyy-mm-dd hh.mm.ss>[ n]` ข้างไฟล์ (ย้ายครบหรือไม่ย้ายเลย: ย้ายไม่ได้กลางทางก็ย้ายคืน)
    แล้วเปิดไฟล์ใหม่ว่าง ๆ; ย้ายไม่ได้ → กลับ `Unopened` พร้อมเหตุผล ไม่มีอะไรถูกลบ
- **Ore ตัวเดียวต่อไฟล์** — Ore สองตัวบนไฟล์เดียวกันต่างนับ id ของเมลใหม่ต่อจากที่ตัวเองโหลดมา แล้วเขียนทับแถวของกันและกัน จึงกันสองชั้น:
  - `only_instance()` (`rune::single_instance`, ทุก platform, demo ใช้ id ของตัวเอง) ใน `run()` ก่อน `App::new()` แตะไฟล์ใด: ตัวที่สองส่งลิงก์ให้
    ตัวแรกแล้วจบ. มันพลาดได้ (ติดต่อตัวแรกไม่ได้ก็ถือว่าตัวเองเป็นตัวแรก, บน Mac ตัวที่รันนอก bundle ไม่นับกับแอป) จึงไม่ใช่สิ่งที่รักษาไฟล์
  - `ore_store::holding::Hold` คือสิ่งที่รักษาไฟล์: lock ของระบบบน `Mail.sqlite.lock` ข้าง ๆ ถือไว้ตลอดอายุของ `Database` (และระหว่าง `set_aside`);
    ระบบปล่อยเองเมื่อ process จบไม่ว่าจบแบบไหน. ไฟล์ lock ไม่ถูกลบ: ลบแล้วสองตัวอาจต่างถือ lock ของคนละไฟล์ชื่อเดียวกัน.
    ตัวที่มาทีหลังรอ 3 s (`CLOSING`: ตัวเก่ากำลังปิด) แล้ว `Error::InUse` → `Mail::InUse(path)`: "Ore is already open" มีแค่ Try Again
    ไม่มี Start Over เพราะไฟล์ไม่ได้เสีย
  - test ที่อยากเห็นไฟล์ขณะ Ore ยังเปิดอยู่อ่านจากสำเนา (`testing::kept_at`)
- **ค้นหาใน body** — `MailStore::search` ตรวจ header ใน memory และถาม `BodyIndex` เรื่อง body; ความหมายของ
  "body มีคำนี้" นิยามครั้งเดียวที่ `ore-core` (`Folded` + `Reach`: Prefix/Whole ตามขอบคำ, ไทยหาได้ทุกที่ในคำ) และ
  `BodyTexts` (ใน memory) คือคำตอบอ้างอิง. บน disk `Database::search_bodies(query.body_needles())` → `BodyHits`
  (bit ละเมล เพราะมันอยู่ใน memory ตลอดที่ค้นอยู่ และคำที่พบบ่อยอยู่ในเมลหลายหมื่นฉบับ) ต้องตอบเหมือนกันทุกกรณี (test เทียบทุก needle × ทุกเมล):
  - search text ของเมล = `body.plain` หรือ preview จนกว่า body จะมา; `save` จด id ของเมลที่ preview เปลี่ยน (ไม่มี body),
    body มาหรือถูกลืม หรือตัวเมลถูกลบ แล้วท้าย save อ่าน text ของมันจากตารางมา index ใหม่ (ไม่มีแล้วก็แค่ออกจาก index); v2 migration index เมลที่มีอยู่แล้ว
  - `IndexText::of` (core) ให้ 2 อย่าง: คำที่ fold แล้วคั่นด้วย space → `search_words` (FTS5 contentless,
    tokenizer `ascii` ที่ตัดแค่ space จึงตัดคำตรงกับ core ทุกตัว) และ Thai runs → `search_thai` (FTS5 `trigram`)
  - `Needle::lookup` (core) บอกวิธีหา: `Word` (prefix/whole token) และ `Thai` (trigram ≥ 3 ตัวอักษร, สั้นกว่านั้น `instr`
    บน Thai ที่เก็บไว้) ตอบตรงเป๊ะ; `Words` (phrase) และ `ThaiRuns` (ไทยปนตัวอื่น) แค่คัดเมลที่ *อาจ* มี แล้วอ่าน text
    มาตรวจด้วย `Needle::is_in` — index ไม่เคยตัดสินเกินที่มันรู้
  - การ fold: ตัวอักษรในช่วงที่ normalizer บอกว่าเป็น NFD อยู่แล้วไม่ต้อง decompose ทีละตัว, ไทยไม่มี case/decomposition
    จึงผ่านตรง (test เทียบกับนิยามทีละตัว); ตำแหน่งต้นฉบับ (`Traced`) เก็บเฉพาะตอน mark คำที่ตรง
- **search text ทีละเมล** — `Database::search_text(id)` (`body.plain` หรือ preview) ให้ excerpt ตัดจาก text เดียวกับที่ค้น
- **demo** — snapshot/scripted run (`rune::is_headless()`) และ `--demo` ใน debug build เปิด demo accounts
  ใน database ใน memory: ไม่อ่านหรือเปลี่ยนเมลจริงของใคร และไฟล์ที่เปิด/บันทึกอยู่ใน folder ของมันเอง (`DEMO_ID`: ตอนเริ่ม Ore
  ล้างไฟล์ที่การบันทึกครั้งก่อนค้างไว้ ซึ่ง Ore จริงที่เปิดอยู่พร้อมกันอาจกำลังเขียน); store สร้างทันทีจึงใช้กับ scene ได้. `--demo` เพิ่ม demo account
  (`add_demo_account`: "Demo", `Provider::Demo`) ข้าง account ของ fixture ซึ่ง sync กับ server ใน memory จริง ๆ;
  snapshot ไม่มี — scene ที่แสดงมัน (`demo-account`, `offline`, `sign-in`) เพิ่มเองในสภาพที่ run ก่อนทิ้งไว้ (sync แล้ว
  ยังไม่ดาวน์โหลด) ผ่าน `Syncing` + `ore_sync::run` เดียวกับ worker
