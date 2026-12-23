---
sources:
  - crates/ore-calendar/src/sync.rs
  - crates/ore-sync/src/calendar.rs
  - crates/ore-sync/src/demo/calendar.rs
  - apps/desktop/src/app/sync/calendars.rs
---

# ปฏิทินบน service (`ore_calendar::sync`, `ore_sync::{calendar, google_calendar}`)

เกี่ยวข้อง: [Google Calendar API](google-calendar.md), [แก้ปฏิทิน](changing-events.md), [Sync ต่อ account](../sync/account-sync.md)

- **`CalendarSession`** — สิ่งที่ขอ service ของปฏิทินทุกชนิด (block, รันบน worker ของ account): `calendars(token)` = รายชื่อ
  ปฏิทิน (`CalendarList`: ทั้งหมดเมื่อไม่มี token, สิ่งที่เปลี่ยนเมื่อมี; token ที่หมดอายุ → อ่านทั้งหมดใหม่เป็น `complete`),
  `palette()` = สีของปฏิทินและ event, `settings()` = ค่าตั้งของ account, `events(calendar, read, page)` อ่าน event ทีละหน้าตาม
  `EventRead` (`Between(window)` = ช่วงที่จะแสดงก่อน, `Since(t)` = ทุกอย่างตั้งแต่ t จบด้วย token, `Changes(token)` = สิ่งที่
  เปลี่ยนหลัง token, `Past(window)` = ช่วงก่อน `HORIZON` ที่ผู้ใช้ไปดู, `Matching(words)` = event ที่มีทุกคำ ไม่ว่าเมื่อไร: สองอย่าง
  หลังไม่เปลี่ยน listing) ได้ `EventsRead::Page { events, removed, next }` (`Next::Page(token)` หรือ `End { token }`) หรือ `Expired`
  (token หมดอายุ: อ่านใหม่), และ `perform(call)` ทำ `Call` ของ store หนึ่งคำขอ → `Answer` หรือ `CallError` (`Gone` = ไม่มี
  แล้ว, `Trouble` = ลองใหม่ทีหลัง, `Server(ServerError)`), และ `subscribe(id)` ใส่ปฏิทินที่ service รู้จักด้วย ID นั้นลงรายชื่อ
  ของ account แสดงพร้อม event → ปฏิทินตามที่รายชื่อมีตอนนี้; ไม่มี หรือ account เห็นไม่ได้ = `Refused(NOT_FOUND)` คำเดียวกัน
  ทุก service ("There’s no calendar with that ID, or it isn’t shared with you."), อยู่ในรายชื่อแล้ว = แสดงอีกครั้ง; `busy(query)`
  ให้เวลาไม่ว่างของแต่ละคนใน window ตาม id ที่ถาม (คนที่ service ไม่ให้ account เห็น = `Unknown`; ผู้ใช้ไม่ได้อนุญาต =
  `Refused` ที่ไม่หยุดปฏิทิน)
- **State machine** (`ore_calendar::sync`) — หนึ่งตัวต่อ account แยกจากของเมล (`ore_core::sync`): service ของปฏิทินที่ล้มหยุด
  แค่ปฏิทิน. `State::{Resting { next, last }, Working(Pass), Paused { until, error, failures }, SignedOut}`, `Last::{Never,
  Synced { at, skipped }, Failed { at, why }}`; `step(&mut State, Event, now) -> Effect` (`List { hurry }`, `Perform`,
  `Read { calendar, page }`, `Changed`, `None`). ใช้กฎหยุดพักของเมลซ้ำ (`ServerError::pause_after`, `is_like`) และ `Status`
  ตัวเดียวกัน (sidebar แสดงแบบเดียวกัน)
  - **Full pass** — อ่านรายชื่อ (`Listed(to_read)`) แล้ว event ของแต่ละปฏิทิน หน้าละหนึ่ง job ตามลำดับ. ปฏิทินที่ยังไม่เคยอ่าน
    อ่านก่อนแค่ช่วงรอบวันนี้ (`GLIMPSE`: 6 สัปดาห์ก่อน 10 สัปดาห์หลัง, `Progress::Later` ต่อท้ายคิว) แล้วส่วนที่เหลือ
    (`Since(now − HORIZON)`, 365 วัน) หลังทุกปฏิทินในรอบได้ดูครั้งแรกแล้ว: account ใหม่เห็นทุกปฏิทินเร็ว; ปฏิทินที่อ่านแล้ว
    อ่านแค่สิ่งที่เปลี่ยน (`Changes(token)`). หน้าต่อไปถามด้วย read เดิม (`Page { read, token }`; token `None` = หน้าแรก)
    แม้เวลาผ่านไประหว่างหน้า
  - เริ่มเมื่อ — ครบ `FULL_PASS_EVERY` (5 นาที) หลังรอบก่อน, ผู้ใช้สั่ง (`Refresh`) หรือ sign in ใหม่ (`SignedIn`), ทางไป service อาจเปิดแล้ว (`Reconnect`),
    ผู้ใช้ดูปฏิทินขณะที่รอบก่อนเก่ากว่า `LOOKED_AFTER` (1 นาที, `Look`) และเมลนำคำเชิญที่ปฏิทินของ account ยังไม่มีมา
    (`Invited`: เหมือน `Refresh` แต่ account ที่หยุดพักรอให้ครบ และที่ signed out ไม่ถามอะไร); ระหว่างรอบ สิ่งเหล่านี้จดไว้ให้
    รอบสั้นตามมา
  - คำขอที่ถึงเวลา (`Due`) — ไปก่อน job ถัดไปของรอบ หรือเป็นรอบสั้นของตัวเองระหว่าง full pass (status คงที่รอบก่อนบอก)
  - ล้ม — ปฏิทินที่อ่านไม่ได้ (refused, garbled …) ถูกข้าม (`Last::Synced { skipped }` + `unread()` บอกเหตุผล) ให้ที่เหลือ
    ไปต่อ; สิ่งที่หยุดทุกอย่าง (ติดต่อไม่ได้, ขอถี่ไป, sign in ถูกปฏิเสธ) หยุดพักนานขึ้นทุกครั้งที่ซ้ำ; ไม่มี credential =
    `SignedOut` จนกว่าจะ `SignedIn` หรือ `Refresh`. `SignedIn` ระหว่าง job ที่ถูกปฏิเสธด้วยรหัสเดิม (`Standing::Renewed`) → รอบใหม่ทันที
    เหมือน sync ของเมล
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
    เมื่อ service ตอบ, `settle(state)` จบด้วย `stopped_for()` เมื่อ account หยุดโดยไม่มี job ของมันเหลือ. `EventRead` / `Page`
    แยกไปอยู่ใน `sync/read.rs`
  - `Search` — ตามการค้นหนึ่งครั้ง (คำของมัน, `Stage::{Reading { missed }, Ended(result)}`): `failed(read, why)` จดเหตุผล
    แรกที่ read ของมันเองล้ม, `settle(state)` จบเมื่อ `searching()` ไม่มี read ของมันเหลือ — ล้มด้วยเหตุผลที่จดไว้, ด้วย error
    ของการหยุดพัก หรือ `NoCredentials` เมื่อ account หยุด ไม่อย่างนั้นสำเร็จ; `searched()` → `Searched::{Searching, Done,
    Failed(error)}`
  - `Past` — เดือน (UTC) ก่อน horizon ที่แต่ละปฏิทินอ่านแล้วตั้งแต่ Ore เปิด: `wanted(calendars, window, now, reading)` ให้แต่ละ
    ช่วงเดือนติดกันที่ยังไม่อ่านและไม่ได้กำลังอ่าน เป็นหนึ่ง stretch ที่จบไม่เกิน horizon — เดินทีละวันในเดือนเก่าอ่านเดือนนั้นครั้งเดียว,
    หน้าปีอ่านเฉพาะเดือนที่ยังไม่อ่าน; `read(calendar, stretch)` จดเมื่อ stretch อ่านจบหน้าสุดท้าย
- **`Job` + `run`** (`ore_sync::calendar::job`) — งานหนึ่งชิ้นบน worker ของ account: `List { token, extras }` (รายชื่อ + สีและ
  ค่าตั้งเมื่อ `extras`; service ที่ไม่ให้สีหรือค่าตั้งแต่ยังตอบอยู่ = คงของเดิม ไม่ทำให้รายชื่อล้ม), `Perform(calls)` (ทีละคำขอ:
  `Gone`/`Trouble`/`Refused` เป็น `Outcome` ของคำขอนั้น, สิ่งที่หยุดทุกอย่างหยุด job และคำขอนั้นกับที่เหลือเป็น `Unreachable`),
  `Read { calendar, read, page }`, `Subscribe { remote }` → `Done` (`Subscribed { remote, result }`), `Busy { query }` → `Done::Busy
  { query, result }`; `Job::failed(error)` =
  ผลเมื่อไม่มี worker ทำได้
- **`Syncing`** (`ore_sync::calendar::syncing`) — ระหว่าง state machine กับ `CalendarStore` เหมือน `Syncing` ของเมล: `wake(now)`
  (คำขอถึงเวลา, full pass ถึงเวลา, หยุดพักจบ), `handle(event)` ทำสิ่งที่ step ขอกับ store (`hurry` คำขอที่รอ, token ของรายชื่อ,
  `claim`, read ของ listing — ครั้งแรกของการอ่านทั้งหมด ทั้งหลังมองสัปดาห์รอบวันนี้ (`Glimpsed` → `Rereading` จาก `HORIZON`:
  event ที่ถูกลบระหว่างนั้นไม่มี token ไหนบอก) และหลัง token หมด เรียก `begin_rereading`) แล้วคืน `Job`, `finished(done)` เอาผลลง
  store (`apply_calendar_list` + สี + ค่าตั้ง, `apply_events` + listing ถัดไป, `answer` → `Setback` ใน `Turn` ให้ app เขียน
  notice) แล้วคืน job ถัดไป; token หมดอายุ (`Expired`) = อ่านใหม่ทั้งหมดจาก `HORIZON`; `next_wake` บอกเวลาที่ต้องปลุก.
  สีและค่าตั้งอ่านกับรายชื่อในรอบแรกแล้วทุก `EXTRAS_EVERY` (1 ชั่วโมง). `look_back(store, window, now)` = ผู้ใช้ไปที่
  `window`: ปฏิทินของ account ที่แสดง (`to_read` ∩ `is_shown`) ได้ `LookBack` ของสิ่งที่ `Past::wanted` ให้ (ลบที่
  `looking_back` อ่านอยู่); `Past` ของ `Syncing` จดเมื่อ `Past` read จบ. `search(store, words, now)` = ทุกปฏิทินที่แสดง ×
  ทุกคำ เป็น `Search` ใหม่ (แทนอันก่อน), `searched(words)` บอกผลเมื่อคำตรงกัน; event ที่เจอลง store ด้วย `apply_events` แบบ
  read อื่น ๆ (ไม่เปลี่ยน listing) การค้นในเครื่องจึงเจอมันทันที. `add(store, id, now)` = ผู้ใช้ขอปฏิทินนั้น (`Adding` ใหม่ +
  `Subscribe`); ปฏิทินที่ service ให้ลง store ด้วย `CalendarStore::take_added` (จับคู่กับแถวในรายชื่อแบบ `apply_calendar_list`
  และทิ้งคำขอเอาออกจากรายชื่อที่ยังรออยู่ของมัน: ผู้ใช้อยากได้มันแล้ว และ service มีมันแล้ว); `take_added()` ให้การเพิ่มที่จบ
  (ID, `Ok(calendar)` หรือเหตุผล). `find_busy(store, query, now)` = ผู้ใช้ถามเวลาว่าง (`Finding` ใหม่แทนอันก่อน + `FindBusy`),
  `take_busy()` ให้คำตอบเมื่อจบ ครั้งเดียว; `give_up(why)` จบทุกอย่างที่ยังรออยู่ (การเพิ่มและคำถาม) เมื่อ line ของ account หยุด
- **`demo::DemoCalendar`** — service ของปฏิทินใน memory ของ account demo และของ test (`DemoCalendarSession` เป็น
  `CalendarSession` ตัวจริง: ทุกอย่างเหนือ session ทำงานเหมือนกับ Google). การเปลี่ยนทุกครั้งได้ version ถัดไป token = version
  (`Changes` ให้ event ที่เปลี่ยนตามที่เป็นตอนนี้ + id ที่ถูกลบ; token ก่อน `expire_tokens` หรือที่ไม่เคยให้ = `Expired`); อ่าน
  หน้าเดียวจบ, รายชื่อให้ทั้งหมดทุกครั้ง. คำขอ: ตรวจว่าสิ่งที่คำขอชี้ยังอยู่ (ไม่อยู่ = `Gone` เหมือน Google; create ที่มีแล้ว =
  สำเนาเดิม) แล้ว**เก็บแถวที่ store คำนวณมากับ call** (`Call::rows`) เป็นของมันพร้อม version, etag และ `updated` จาก clock
  ที่ให้มา: กฎของการแก้มีที่เดียวคือ store. event เดี่ยวหรือ series ที่ลบถูกเก็บไว้ข้าง ๆ พร้อม instance ของมัน (restore ได้),
  instance ที่ยกเลิกอยู่เป็นแถวยกเลิกตราบที่ series ยังอยู่, ย้าย = ลบจากต้นทาง + แถวที่ปลายทาง, call ที่ขอ (Pending) = Google
  Meet ทันที (call เดิมทุกครั้งต่อ request id). `Matching` ให้ event ที่ไม่ยกเลิกซึ่งมีทุกคำ (fold แบบเดียวกับ `ore-core`) ในชื่อ ที่
  รายละเอียด organizer หรือแขก. `with_shared(calendars)` = ปฏิทินที่ account เพิ่มลงรายชื่อได้ด้วย ID (ไม่สนตัวพิมพ์): ที่แชร์ให้
  และที่ account เอาออกไป (เพิ่มกลับได้, event ยังอยู่). `busy(query)` อ่านจาก event ของปฏิทินของคนนั้นเมื่ออยู่ในรายชื่อหรือ
  แชร์ให้ (`busy_times`, วันอ่านใน zone ของปฏิทิน) ไม่งั้น `Unknown`. `put` / `delete` / `list` = การเปลี่ยนจากเครื่องอื่น, `fail_with`
- **ปฏิทิน (`app/sync/calendars`)** — `Servers::calendar(account)` ให้ `CalendarSession` ที่ยังไม่ทำงานจน worker ส่ง job
  (`None` = Ore ยังไม่เก็บปฏิทินของ account แบบนั้น: Outlook, iCloud, IMAP, Gmail ด้วย app password ซึ่งไปไม่ถึงปฏิทิน); `Providers`: demo → `DemoCalendar` ต่อ account
  (`demo::calendar`, อันเดียวกันตั้งแต่ครั้งแรก), Gmail → `GoogleCalendarAccount::session()` บน `GoogleAccount` ตัวเดียวกับ Gmail
  (`AccessTokens` ชุดเดียว, quota ของ Google Calendar ชุดเดียวต่อ account). `CalendarSyncs` อยู่ใน `Syncs` (ใช้ `Servers` และ wake ร่วม): ทุก poll ตาม account ใน `MailStore`
  (account ใหม่ได้ `calendar::Syncing` + worker `ore-calendar` ของมันบน `serving::serve`, account ที่หาย = ปล่อย worker และ
  `CalendarStore::remove_account` ทุก account ที่ store ปฏิทินมีแต่เมลไม่มี) แล้วรับ `Done`, ส่ง job ถัดไป; `next_wake` ของปฏิทิน
  รวมกับของเมลใน `SYNC_DUE` เดียว
  - Get Mail → `Refresh` ปฏิทินด้วย (และนับ worker ปฏิทินใน `can_refresh`); Refresh Calendars (⇧⌘N ขณะครึ่งปฏิทินแสดง,
    เมนู Calendar, ปุ่ม ⟳ บน toolbar ถัด + `header::refresh_button`, key `calendar-refresh`) → `refresh_all_calendars` ถามเฉพาะ service ของปฏิทิน; ตื่นจาก sleep → `Reconnect`, sign in ใหม่ของ account
    ที่มีอยู่ → `refresh_calendars(account)`
  - ผู้ใช้ดูปฏิทิน (สลับมาครึ่งปฏิทิน หรือหน้าต่างกลับมา focus ขณะครึ่งปฏิทินแสดง) → `Look` ทุก account
    (`look_at_calendars`) และ zone ถูกถามระบบใหม่ (`format::reread_zone`: jiff จำคำตอบไว้หลายนาที เครื่องที่ย้าย zone ระหว่าง
    ที่ผู้ใช้ไม่อยู่จึงเห็น "วันนี้" ใหม่ทันทีที่กลับมา ไม่ใช่อีกหลายนาที); ทุก poll ขณะครึ่งปฏิทินแสดง ถ้า `reading_window` ของหน้าเปลี่ยนจากที่ขอครั้งก่อน → `look_back` ทุก
    account (`look_back_in_calendars`) — ขอเฉพาะเมื่อหน้าเลื่อน ไม่ใช่ทุก frame: ช่วงที่อ่านไม่ได้จึงไม่ถูกขอรัว; สลับไปเมล
    ลืมหน้าที่ขอแล้ว กลับมาจึงขอสิ่งที่อ่านไม่ได้อีกครั้ง
  - ค้นบน service — `search_calendar_services(words)` ให้ `Syncing::search` ของทุก account (ปัญหาเป็น notice),
    `calendar_services_searched(words)` ให้ `(account, Searched)` ตามลำดับ account เฉพาะ account ที่มีปฏิทิน;
    `follow_calendars_now` (scene, test) ทำงานของปฏิทินจนนิ่งบน thread ที่เรียก
  - เพิ่มปฏิทินด้วย ID — `App::add_calendar(account, id)` (`CalendarHost::add_calendar`) ให้ `Syncing::add` ของ account นั้น;
    account ที่ไม่มี line ปฏิทินได้คำตอบทันที (`Unavailable`: "Ore isn’t keeping this account’s calendars up to date right
    now. Get Mail tries again."). ทุก poll `answer_added` ส่งทุกการเพิ่มที่จบ (`CalendarSyncs::take_added`: ของแต่ละ line +
    `given_up` ของ line ที่หยุดเองหรือถูกปล่อย ซึ่ง `give_up(worker_stopped())` ก่อน) ให้ `calendar_added` ของ feature: ทุกการขอ
    ได้คำตอบเสมอ sheet จึงไม่ค้างรอ. poll ที่เปลี่ยนอะไร, `remove_account` และ `make_calendar_choice` เรียก
    `ore_feature_calendar::follow`: sheet ที่สิ่งของมันหายไป (ปฏิทินของ Calendar Settings, account ของ Add Calendar) ปิดตาม,
    event ที่เลือกกับเมนูของมันถูกปล่อยเมื่อไม่มีหน้าหรือการค้นวาดมัน (หายไป, ปฏิทินซ่อน, หรือคำเชิญที่ปฏิเสธขณะ Show declined
    events ปิด) — ปุ่มและเมนู Event จึงไม่ทำกับ event ที่มองไม่เห็น
  - หาเวลา — `App::find_busy(account, query)` (`CalendarHost::find_busy`) ให้ `Syncing::find_busy` ของ account นั้น; ไม่มี line =
    ตอบทันทีด้วย `Unavailable` คำเดียวกับการเพิ่มปฏิทิน (`not_kept`). ทุก poll (และหลังขอ) `answer_found` ส่งคำตอบที่จบ
    (`CalendarSyncs::take_found` → `Found { account, query, result }`: ของแต่ละ line + `unasked` ของ line ที่หยุด ซึ่ง
    `give_up` ก่อน) ให้ `busy_found` ของ feature: Find a Time ได้คำตอบเสมอ ไม่ค้างรอ
  - `Setback` → notice ต่อ account หนึ่งประโยคต่อชนิด (`told`): ถูกลบที่อื่น ("… was deleted elsewhere, so your change is let
    go."), ไม่ถูกบันทึก (เก็บไว้ลองใหม่), kind ที่ account เก็บไม่ได้ (ไม่เสนออีก), ถูกปฏิเสธ (คำตาม `Work`: "refused to delete an
    event, so it’s back." …; หลายอันรวมเป็นจำนวน)
  - worker ที่หยุดเอง → บอกผู้ใช้ ("Ore stopped keeping …’s calendars up to date …"), account อยู่ใน `stopped` จน Get Mail;
    คำขอที่ถามไปแล้วแต่คำตอบไม่มีวันมา (worker หยุดกลาง `Perform`) กลับไปรอ (`store.lose_answers` = `Unreachable`; call
    ครั้งหน้าบอก `reached` ให้ดูก่อนว่าทำไปแล้วหรือยัง) และ Get Mail ถามมันใหม่ — ไม่งั้นมันค้าง `Asked` จนปิด Ore;
    `is_settled` รอจนไม่มีปฏิทินไหนอยู่ระหว่าง pass
