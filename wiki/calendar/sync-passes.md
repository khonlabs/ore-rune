---
sources:
  - crates/ore-calendar/src/sync.rs
---

# รอบของ sync ปฏิทิน (`ore_calendar::sync`)

เกี่ยวข้อง: [ปฏิทินบน service](sync.md), [แก้ปฏิทิน](changing-events.md), [Sync ต่อ account](../sync/account-sync.md)

State machine หนึ่งตัวต่อ account แยกจากของเมล (`ore_core::sync`): service ของปฏิทินที่ล้มหยุดแค่ปฏิทิน.
`State::{Resting { next, last }, Working(Pass), Paused { since, until, error, failures, order }, SignedOut}`, `Last::{Never,
Synced { at, skipped }, Failed { at, why }}`; `step(&mut State, Event, now) -> Effect` (`List { hurry }`, `Perform`,
`Read { calendar, page }`, `Changed`, `None`) และ `ore_sync::calendar::Syncing` ทำสิ่งที่ขอกับ store และ worker. ใช้กฎหยุดพัก
ของเมลซ้ำ (`ServerError::pause_after`, `is_like`) และ `Status` ตัวเดียวกัน (sidebar แสดงแบบเดียวกัน)

- **Full pass** — อ่านรายชื่อ (`Listed(to_read)`) แล้ว event ของแต่ละปฏิทิน หน้าละหนึ่ง job ตามลำดับ. ปฏิทินที่ยังไม่เคยอ่าน
  อ่านก่อนแค่ช่วงรอบวันนี้ (`GLIMPSE`: 6 สัปดาห์ก่อน 10 สัปดาห์หลัง, `Progress::Later` ต่อท้ายคิว) แล้วส่วนที่เหลือ
  (`Since(now − HORIZON)`, 365 วัน) หลังทุกปฏิทินในรอบได้ดูครั้งแรกแล้ว: account ใหม่เห็นทุกปฏิทินเร็ว; ปฏิทินที่อ่านแล้ว
  อ่านแค่สิ่งที่เปลี่ยน (`Changes(token)`). หน้าต่อไปถามด้วย read เดิม (`Page { read, token }`; token `None` = หน้าแรก)
  แม้เวลาผ่านไประหว่างหน้า. ปฏิทินที่ไม่แสดงและไม่เคยอ่านไม่ถูกอ่าน (ไม่มีใครเห็น และเป็นหนึ่งปีของ event)
- แสดงปฏิทินที่ไม่เคยอ่าน (`Shown(calendars)`) — อ่านถัดจาก job ที่ทำอยู่ หรือเป็นรอบเงียบของตัวเอง เว้นแต่รอบที่ทำอยู่จะอ่านมันอยู่แล้ว:
  ผู้ใช้ติ๊กปฏิทินแล้วเห็น event ทันที ไม่ใช่รอ full pass หน้า. หยุดพักหรือ signed out = full pass ที่ตามมาอ่าน
- เริ่มเมื่อ — ครบ `FULL_PASS_EVERY` (5 นาที) หลังรอบก่อน, ผู้ใช้สั่ง (`Refresh`) หรือ sign in ใหม่ (`SignedIn`), ทางไป service อาจเปิดแล้ว (`Reconnect`),
  ผู้ใช้ดูปฏิทินขณะที่รอบก่อนเก่ากว่า `LOOKED_AFTER` (1 นาที, `Look`) และเมลนำคำเชิญที่ปฏิทินของ account ยังไม่มีมา
  (`Invited`: เหมือน `Refresh` แต่ account ที่หยุดพักรอให้ครบ และที่ signed out ไม่ถามอะไร); ระหว่างรอบ สิ่งเหล่านี้จดไว้ให้
  รอบสั้นตามมา
- คำขอที่ถึงเวลา (`Due`) — ไปก่อน job ถัดไปของรอบ หรือเป็นรอบสั้นของตัวเองระหว่าง full pass (status คงที่รอบก่อนบอก): service
  ได้สิ่งที่เปลี่ยนที่นี่ก่อนจะบอกว่าปฏิทินเป็นอย่างไร. แต่เมื่อคำขอเองคือสิ่งที่หยุดทุกอย่าง รอบหลังหยุดพักอ่านก่อนแล้วส่งทีหลัง
  (`Order::ReadFirst`) และคำขอรอตามเวลาของมันเอง (`List { hurry: false }`) ไม่งั้นการเปลี่ยนเดียวที่ service ล้มทุกครั้งจะถูกถาม
  ก่อนเสมอและไม่มีอะไรถูกอ่านอีกเลย; ผู้ใช้สั่งเอง (`Refresh`, `SignedIn`) = ลองคำขอทันที แต่ยังหลังการอ่าน. worker ที่หยุดเอง
  อาจหยุดเพราะคำขอเหมือนกัน ตัวที่มาแทนจึงเริ่มที่ `State::restarted`: ครบเวลาทันที อ่านก่อน (เมลทำแบบเดียวกัน)
- ล้ม — ปฏิทินที่อ่านไม่ได้ (refused, garbled …) ถูกข้าม (`Last::Synced { skipped }` + `unread()` บอกเหตุผล) ให้ที่เหลือ
  ไปต่อ; สิ่งที่หยุดทุกอย่าง (ติดต่อไม่ได้, ขอถี่ไป, sign in ถูกปฏิเสธ) หยุดพักนานขึ้นทุกครั้งที่ซ้ำ; ไม่มี credential =
  `SignedOut` จนกว่าจะ `SignedIn` หรือ `Refresh`. `SignedIn` ระหว่าง job ที่ถูกปฏิเสธด้วยรหัสเดิม (`Standing::Renewed`) → รอบใหม่ทันที
  เหมือน sync ของเมล. ทางที่เปิดใหม่ (`Reconnect`) เริ่มนับการล้มใหม่: job ที่ถามไปบนทางเดิมแล้วล้ม (`Standing::Reopened`)
  ไม่บอกอะไรเรื่องทางใหม่ จึงลองอีกใน `TRY_AGAIN_AFTER` (5 วินาที) ไม่ใช่พักตามจำนวนครั้งที่สะสม และขณะหยุดพักไม่ลองถี่กว่านั้น
  แม้เครือข่ายจะเปิดปิดรัว ๆ.
- ย้อนไปก่อน `HORIZON` (`LookBack(stretches)`) — sync เก็บแค่หนึ่งปีย้อนหลัง; หน้าที่ไปไกลกว่านั้นให้ปฏิทินที่แสดงอ่านช่วงนั้น
  (`Past(window)`) เป็นรอบเงียบของตัวเองระหว่าง full pass (status คงที่รอบก่อนบอก) หรือต่อท้าย job ของรอบที่ทำอยู่; หยุดพัก
  หรือ signed out = ไม่อ่าน. ช่วงที่อ่านไม่ได้ไม่ทำให้ปฏิทินเป็น "อ่านไม่ได้" (`skipped`): ปฏิทินยังตรงกับ service อยู่ และช่วงนั้น
  ถูกขออีกเมื่อผู้ใช้กลับไปดู. `State::looking_back()` บอกช่วงที่กำลังอ่านหรือรออยู่ในรอบ (ไม่มีสถานะเก็บซ้ำ)
- ค้นบน service (`Search(reads)`) — คู่ (ปฏิทิน, คำ) แต่ละคู่เป็น `Matching` read ข้าง ๆ แบบเดียวกับ `Past`: รอบเงียบของตัวเอง
  ระหว่าง full pass หรือต่อท้าย job ของรอบที่ทำอยู่ โดยแทน search read ที่ยังไม่เริ่ม (คำใหม่แทนคำเก่า; read ที่ทำอยู่ทำจนจบ);
  หยุดพักหรือ signed out = ไม่ค้น; ล้มก็ไม่ทำให้ปฏิทินเป็น "อ่านไม่ได้". `State::searching()` บอก read ที่กำลังค้นหรือรออยู่
- เพิ่มปฏิทิน (`Subscribe(id)`) — job `Subscribe` ต่อจาก job ที่ทำอยู่ (ก่อนที่เหลือของรอบ ต่อจากปฏิทินอื่นที่กำลังเพิ่ม)
  หรือรอบของตัวเองระหว่าง full pass; หยุดพักอยู่ = ลองใหม่ทันทีโดยเพิ่มก่อน; signed out = ไม่ขอ. service ใส่ลงรายชื่อแล้ว
  (`Subscribed(Some(calendar))`) → อ่านปฏิทินนั้นต่อทันที (ช่วงรอบวันนี้ก่อน); ปฏิเสธไม่ทำให้รอบล้ม (ผู้ใช้รู้เหตุผลใน sheet).
  สิ่งที่ผู้ใช้ขอ (เพิ่ม, read ข้าง ๆ) ที่รอบไม่ได้ทำเพราะจบก่อน ไปต่อหลังรอบนั้น: ใน full pass ถัดไปหรือรอบของตัวเอง.
  `State::subscribing()` บอก ID ที่กำลังเพิ่มหรือรออยู่, `stopped_for()` บอกเหตุที่ account ไม่ขออะไร (หยุดพัก, signed out)
- หาเวลาว่าง (`FindBusy(query)`) — job `Busy` ต่อจาก job ที่ทำอยู่ แทนคำถามก่อนหน้าที่ยังไม่ได้ถาม (ผู้ใช้ไปวันอื่นแล้ว) หรือรอบ
  ของตัวเองระหว่าง full pass; หยุดพักหรือ signed out = ไม่ถาม. ตอบ (`FoundBusy`) หรือล้มก็ไม่ทำให้รอบล้ม (ผู้ใช้เห็นเหตุผลใน
  sheet). `State::finding_busy()` บอกคำถามที่กำลังถามหรือรออยู่
- `Adding` — ตามการเพิ่มหนึ่งครั้ง (ID, `Stage::{Asking, Ended(result)}`): `answered(result)` เมื่อ service ตอบ,
  `settle(state)` จบด้วย `stopped_for()` เมื่อ account หยุดโดยไม่มี job ของมันเหลือ
- `Finding` (`sync/finding.rs`) — ตามคำถามหนึ่งครั้ง (`BusyQuery`, `Stage::{Asking, Ended(result)}`): `answered(result)`
  เมื่อ service ตอบ, `settle(state)` จบด้วย `stopped_for()` เมื่อ account หยุดโดยไม่มี job ของมันเหลือ.
- `Search` — ตามการค้นหนึ่งครั้ง (คำของมัน, `Stage::{Reading { missed }, Ended(result)}`): `failed(read, why)` จดเหตุผล
  แรกที่ read ของมันเองล้ม, `settle(state)` จบเมื่อ `searching()` ไม่มี read ของมันเหลือ — ล้มด้วยเหตุผลที่จดไว้, ด้วย error
  ของการหยุดพัก หรือ `NoCredentials` เมื่อ account หยุด ไม่อย่างนั้นสำเร็จ; `searched()` → `Searched::{Searching, Done,
  Failed(error)}`
- `Past` — เดือน (UTC) ก่อน horizon ที่แต่ละปฏิทินอ่านแล้วตั้งแต่ Ore เปิด: `wanted(calendars, window, now, reading)` ให้แต่ละ
  ช่วงเดือนติดกันที่ยังไม่อ่านและไม่ได้กำลังอ่าน เป็นหนึ่ง stretch ที่จบไม่เกิน horizon — เดินทีละวันในเดือนเก่าอ่านเดือนนั้นครั้งเดียว,
  หน้าปีอ่านเฉพาะเดือนที่ยังไม่อ่าน; `read(calendar, stretch)` จดเมื่อ stretch อ่านจบหน้าสุดท้าย
