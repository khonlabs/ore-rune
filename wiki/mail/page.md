---
sources:
  - crates/ore-page/src
  - apps/desktop/src/app/bodies.rs
  - features/reader/src/body.rs
  - crates/ore-net/src
---

# หน้าเมลที่วาด (`ore-page`, `app/bodies`)

เกี่ยวข้อง: [Document](document.md), [จัดหน้าเมล](layout.md), [รูปในเนื้อความ](../writing/pictures.md)

## วาด (`crates/ore-page`)

ใช้โดย `reader/body.rs` และ `composer/enclosed.rs` ผ่าน `view` ตัวเดียว. ทุกอย่างมีตำแหน่งจาก [`ore-layout`](layout.md) แล้ว ที่นี่แปลงแต่ละ `Fragment` เป็น element
ที่ตำแหน่งนั้น

- **หน้าที่ออกแบบ กับคำที่ไม่มีดีไซน์** — หน้าที่ออกแบบวาดด้วยสี ฟอนต์ และขนาดของมัน บนพื้นของ scheme ที่มันเลือกสีไว้ (`Scheme::pages`: หน้าขาวแม้หน้าต่างมืด) และโต *ทั้งหน้า*
  ตาม `TextScale` เพื่อให้ยังเป็นดีไซน์เดิม. คำที่ไม่มีดีไซน์ใช้ตัวอักษร สี และระยะของ Ore (`ore_ui::prose`) และโตแค่ตัวอักษร
- **กฎ "ไม่มี gradient ไม่มีเงา" เป็นของ UI ของ Ore** ไม่ใช่ของเมล: ในหน้าเมลวาดทุกอย่างที่ผู้ส่งวาด (gradient, เงา, รูปพื้นหลัง, เส้นทุกแบบ)
- **วาดครั้งเดียว** — หน้าต่าง build view ใหม่ทุกปุ่มที่กด แต่จัดหน้าเมลยาว ๆ นานกว่าหนึ่ง frame (หน้าตาราง 6,400 cell ราว 60 ms) หน้าจึงถูกเก็บไว้ด้วย `rune::memo` จนกว่าสิ่งที่มัน
  วาดจากจะเปลี่ยน. **ทุกค่าใหม่ที่การวาดอ่าน ต้องอยู่ใน `Page::drawn_from`** ไม่งั้นหน้าค้างของเก่า; test ของ crate เปิด `verify_memos` แบบ strict ซึ่งวาดใหม่ทุกครั้งแล้วเทียบ
  จึงจับได้เอง. เมลทั่วไปเปิดครั้งแรก 6–24 ms วาดซ้ำราว 0.3 ms (release)
- **ข้อความ** (`text.rs`) — บรรทัดตัดตามที่ layout บอก: ขึ้นบรรทัดที่เต็มเป็น `\n` ที่ไม่ถูก copy. ตัวพิมพ์ใหญ่และระยะระหว่างตัวอักษรเป็นการวาดเท่านั้น สิ่งที่ copy อ่านออกเสียง และค้นเจอ
  ยังเป็นคำที่หน้าเขียน. เลือกได้ผ่าน `ore_ui::widgets::selectable` ด้วย Kit ของ *หน้านั้น* แถบคลุมจึงเห็นบนหน้าขาวแม้หน้าต่างมืด
- **ฟอนต์** (`typefaces.rs`) — ฟอนต์ที่หน้าขอถ้าเครื่องมี ไม่มีก็ตัวที่กว้างเท่ากัน (Arial → Liberation Sans, Calibri → Carlito) บรรทัดจึงตัดที่เดิม แล้วจึงตัวถัดไปในรายชื่อ. ชื่อที่หมายถึง
  "ของระบบ" (`sans-serif`, `-apple-system`) คือฟอนต์ของ Ore. ความสูงของอักษรที่ฟอนต์หลักไม่มี (ไทย อาหรับ จีน…) มาจากตาราง `scripts.rs` เพราะ Rune บอกความกว้างของ
  ฟอนต์สำรองแต่ไม่บอกความสูง — ถ้า Rune บอกได้เมื่อไร ตารางนี้เลิกใช้ได้
- **ลิงก์** สี ink ขีดเส้นใต้จาง ๆ เว้นแต่หน้ากำหนดเอง (ไม่ใช้ signal); ลิงก์ที่เสี่ยงขึ้น dialog บอกเหตุผล และแสดง address โดยเน้น host แบบ address bar ก่อนเปิด
  (`links::press`; Cancel เป็นปุ่ม default ที่ Return/Space/Escape ไปถึง, เปิดลิงก์ได้ต้องกด Open Link เท่านั้น). `LinkCheck` ดูคำของลิงก์ในทุก reading ของหน้า ไม่ใช่แค่ที่แสดงอยู่
- **รูปจากเว็บ** ซ่อนไว้จนผู้ใช้กด Load Images ทีละข้อความ เว้นแต่เลือกใน Settings ให้โหลดเอง — `RemoteContent::loads_unasked(in_junk)`: เมลใน Junk
  (`MailStore::is_junk`) ไม่โหลดเองเด็ดขาด; `reader::loads_remote_images` เป็นที่เดียวที่ตัดสิน ทั้ง reader และ app ใช้. ระหว่างนั้น alt text ยืนแทนในกรอบขนาดที่หน้าให้รูป:
  คำที่เกินกรอบลงท้ายด้วย "…" และ hover เห็นทั้งหมด; รูปที่ไม่มี alt เก็บแต่ที่ของมัน. รูปที่กำลังมาและหน้าบอกขนาดเป็นพื้นจาง ๆ หน้าจึงไม่กระโดดเมื่อรูปมาถึง
- **สิ่งที่ตัดไว้** (`trimmed.rs`) — ประวัติและ signature ที่ [`fresh`](chat.md) แยกออก อยู่ใต้ปุ่มสามจุดตรงที่มันเคยอยู่

- **ภาษาที่ไม่เว้นวรรคระหว่างคำ (ไทย, ลาว, เขมร, พม่า)** ตัดบรรทัดระหว่างคำตามพจนานุกรม ไม่ใช่แค่ที่ช่องว่าง: Rune เอาขอบคำจาก ICU
  ของระบบบน macOS (`libicucore`), จากพจนานุกรมตัดบรรทัดของ ICU4X ที่ฝังไว้บน Windows และจากพจนานุกรม ICU4X บน Linux. ใน debug build
  บน macOS จะเห็น `ICU4X data error: No segmentation model for complex script: Thai` ทุกครั้งที่วาดข้อความไทย — มาจากรอบแรกของ ICU4X
  ที่ตั้งใจไม่มีพจนานุกรมก่อน Rune เติมขอบคำจากระบบ, release build ไม่พิมพ์, การตัดบรรทัดถูกต้อง (test
  `thai_written_without_spaces_wraps_between_its_words` ใน `ore-page`); ที่ควรแก้คือ Rune ไม่ส่ง run ของภาษาเหล่านี้ผ่านรอบนั้น
  เมื่อมีพจนานุกรมของระบบ — ไม่ใช่ link พจนานุกรม ICU4X (~3.8 MB) เข้า Ore บน macOS

## โหลด (`app/bodies`)

ผ่าน `ReaderHost::{reading, picture}`:

- body ขอจาก disk thread ตอนข้อความถูกแสดง; ไม่มีบน disk → `App::body_missing` ขอจาก server ของมัน (`app/sync`)
  (`Stage`: Fetching → [Downloading →] Parsing → Read | Unavailable | Failed(`ServerError`); draft ที่ถูกแก้บน server → Outdated คือแสดง
  ของเดิมระหว่างอ่านใหม่ [| Stale เมื่ออ่านใหม่ไม่ได้]: [ดาวน์โหลด](../sync/downloads.md)); reader เห็นเป็น `Reading`: Pending
  (ไม่แสดงอะไรช่วงที่ปกติใช้ — ไม่ให้หน้ากระโดดจาก preview เป็น body — แล้วเป็น `Loader` เมื่อนานถึง 0.5 s), Read (Document),
  Unavailable (ไม่มี body และไม่อยู่บน server ที่ Ore ไปถึง หรืออ่านไม่ได้ — แสดง preview แทน), Failed (server ให้ไม่ได้:
  callout เตือนบอกเหตุผล + Try Again เหนือ preview; Try Again = `Bodies::forget` ให้อ่านใหม่ disk ก่อนแล้ว server;
  `Refused` (หายไปแล้ว, ใหญ่กว่าที่ Ore อ่าน) ไม่มีปุ่ม เพราะขอกี่ครั้งก็ได้คำตอบเดิม;
  server ไม่ให้ account เข้าแล้ว (`wants_sign_in`) และ account มี `Reconnection` → ปุ่ม Reconnect… (`reader-reconnect-{id}`,
  `ReaderHost::reconnect` → `accounts::renew`) แทน Try Again เพราะขอซ้ำไม่ช่วย; sign in ใหม่สำเร็จ (`end_sign_in` →
  `App::reconnected`) → `Bodies::forget_failed` ของ account นั้น body จึงมาเองโดยไม่ต้องกดอะไรอีก; ที่ล้มเพราะไม่มี connection มาเองเช่นกัน
  เมื่อ sync ไปถึง server อีกครั้ง: ดู [ดาวน์โหลด](../sync/downloads.md))
- body ที่ server ให้ไม่ได้ถูกปล่อยเมื่อไม่ได้แสดง (แม้อยู่ใน 8 ล่าสุด) เปิดอีกครั้งจึงลองใหม่
- body ไม่เกิน 16 KB แปลงเป็น Document ใน frame ที่มาถึง (~2 ms); ยาวกว่านั้นแปลงบน worker (`rune::task::spawn`)
- รูป `cid:` มาจาก `InlineImage` ที่มากับ body ซึ่งเก็บไว้คู่กับ Document
- รูป decode บน image worker ของ Rune (`Loader::decode`): ไม่เกิน 4096 px ต่อด้าน / 16 Mpx ตามขนาดจริง (ภาพเคลื่อนไหวจึงเคลื่อนไหว); ใหญ่กว่านั้น
  เช่นรูปจากกล้อง ย่อระหว่าง decode เหลือด้านละไม่เกิน 2048 px จนถึง 120 Mpx, เกินนั้นแสดงคำของมัน;
  แต่ละรูปเป็น state machine `Slot` (Fetching → Decoding → Decoded | Missing)
- รูปจากเว็บในเมลที่ได้รับ fetch เฉพาะข้อความที่ผู้ใช้อนุญาต (รูปที่ผู้ใช้วางเองมากับคำที่ copy: [รูปในเนื้อความ](../writing/pictures.md)) ผ่าน `ore_net::Fetch` ที่ inject ได้ (test ไม่ออกเน็ต) ทีละไม่เกิน
  4 request (`Workers`, `app/workers.rs`); job ที่ยังรอของข้อความที่ปิดไปแล้วถูกทิ้ง
- เก็บ Document + รูปของข้อความที่แสดงอยู่ และ 8 ข้อความล่าสุด; ที่เหลือปล่อย
- เมลดีไซน์ end to end (`app/bodies/designed_tests.rs`): หน้าตัวอย่างใน `app/bodies/designed/` (แต่งขึ้นเอง ไม่ใช่เมลของใคร —
  รายงานแบบการ์ด, จดหมายจาก Outlook, newsletter ที่มี dark styles, ใบแจ้งค่าบริการภาษาไทย, แบนเนอร์บนรูปพื้นหลัง, รหัสเข้าระบบบนตารางที่มี
  gutter เป็น point แถวที่ปล่อยให้ browser เริ่มเอง และลิงก์ท้ายเมลตัวพิมพ์ใหญ่เว้นระยะตัวอักษรที่มีจุดคั่นในบรรทัด, แจ้งเตือน
  ความปลอดภัยของบัญชีบนตารางที่หน้าไม่ตั้ง width — กว้างตามเนื้อหาภายใน `max-width` ระหว่าง gutter 8 pt) อ่านผ่าน
  `ore_mime` แล้ววาดโดย reader ในหน้าต่างของ Ore ทั้งสว่างและมืด ที่ขนาดเปิดและแคบสุด; วัดจากที่วาดจริง: ตำแหน่ง, ไม่มีอะไรเลยขอบ
  body, และตำแหน่งกับสีของตัวอักษรจากพิกเซล (`Runtime::capture_subtree_pixels` — กล่องของข้อความกว้างเท่ากล่องเสมอ ไม่ว่าบรรทัดชิดด้านไหน
  และสีของ run ไม่อยู่ใน `ElementInfo`); ลากเลือก, Copy และกดลิงก์ด้วย pointer ตรงที่ตัวอักษรวาดอยู่ และแถบคลุมของสิ่งที่เลือก
  เห็นบนหน้าที่มันอยู่ (พื้นใต้คำเป็นสี selection ของ Kit หน้านั้น). เมลดีไซน์แบบใหม่ที่วาดผิดควรได้หน้าตัวอย่างที่นี่

## คำขอไปเว็บ (`ore-net`)

`Web` (ureq agent ของรูปกับของ API): HTTPS เท่านั้นรวม redirect (ไม่เกิน 5), cert ตรวจแบบเดียวกับ browser
ของ OS (platform verifier), ไม่ส่ง cookie หรือ referrer, user agent กลาง ๆ; รูป: timeout 30 s, ไม่เกิน 8 MB; API (`Http`):
status ใดก็ได้เป็นคำตอบ (body ของ 4xx บอกเหตุผล; ขาดกลางทางก็ยังเป็นการปฏิเสธ), ยาวไม่เกินที่ request รับ (`Request::takes`: `ANSWER`
32 MB ตามปกติ; source ของเมลทั้งฉบับขอถึง `LONGEST_SOURCE` 256 MB เพราะ Outlook ให้เมลหนึ่งมีไฟล์ได้ 150 MB = 205 MB เป็น base64
และ Gmail ห่อ source เป็น base64 อีกชั้น; ที่บอกความยาวเกินไม่ถูกอ่านเลย). เวลานับจากที่ไม่มีอะไรขยับ ไม่ใช่จากต้น request: ส่งไม่ออกเลย
`STUCK` (60 s) หรือเงียบนานกว่าที่สิ่งที่ขอควรใช้ (`Request::quiet`: `QUIET` 45 s ตามปกติ, `TAKING_IN` 2 นาที เมื่อ body ใหญ่กว่า
`LIGHT` 256 KB หรือ request ที่ทำซ้ำไม่ได้, `THINKING` 5 นาที: model ที่คิดก่อนตอบ) — เมลใหญ่บน connection ช้าจึงไปจนจบ และ
connection ที่ตายแล้วไม่ถ่วง account ห้านาที. `Http::let_go` ทิ้ง connection ที่เก็บไว้ใช้ซ้ำ (agent ใหม่). ไม่มีคำตอบ
แยกสองแบบ: `Unreachable` (ยังไม่ได้ถาม: หาชื่อ server ไม่เจอ, ต่อไม่ติด, cert ไม่ผ่าน, ขาดก่อน request ออกครบ — ลองใหม่เองได้) /
`Unanswered` (ขาดหรือเงียบหลัง request ออกครบ: server อาจได้ไปทั้งก้อน — เมลที่ส่งอาจไปแล้ว). แยกด้วย *เมื่อไหร่* ที่ล้ม ไม่ใช่ด้วยชนิดของ
error (`reaching.rs`): resolver, connector และ connection ที่เขียนไม่ออกติดเครื่องหมาย `NotAsked` — byte ที่ระบบไม่รับไปส่งไม่มีทางถึง
server และ `Content-Length` บอก server เองว่าที่ได้ไปไม่ครบ

- **server ที่ตอบก่อนได้ request ครบ** (413 ของไฟล์ที่ใหญ่เกิน) — ureq เขียน body จนจบก่อนอ่าน และเขียนไม่ออก = ล้มทั้งคำขอ คำตอบที่มาถึงแล้วจึงหาย.
  `Lasting` อยู่ *ใต้* TLS (rustls ส่งของค้างก่อนอ่านเสมอ เขียนไม่ออกจึงอ่านไม่ได้): เขียน request ไม่ออกแล้วกลืนที่เหลือ อ่านคำตอบที่มาถึงก่อนขาด
  ไม่มี → `NotAsked`; TLS เขียนเองระหว่างอ่านคำตอบได้ (KeyUpdate) ล้มตอนนั้นไม่นับ เพราะ request ออกครบแล้ว (`Going`) — นับผิดคือเมลไปสองฉบับ. `Listening` อยู่ *เหนือ* TLS: ฟังทุกครั้งที่ส่งไปเป็นสองเท่าของครั้งก่อน เริ่มที่ 1 MB (Windows ฟังทีละ 0.5 s จึงฟังน้อยครั้ง) ถูกปฏิเสธ
  (4xx/5xx) → ไม่ส่งต่อ และไม่ใช้ connection นั้นซ้ำ; ตอบรับหรือชี้ไปที่อื่นก่อนครบ → ส่งต่อจนจบ
