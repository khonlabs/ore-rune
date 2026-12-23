---
sources:
  - crates/ore-sync/src/calendar.rs
  - crates/ore-sync/src/reach.rs
  - crates/ore-sync/src/demo/calendar.rs
  - apps/desktop/src/app/sync/calendars.rs
---

# ปฏิทินบน service (`ore_sync::calendar`)

เกี่ยวข้อง: [รอบของ sync](sync-passes.md), [Google Calendar API](google-calendar.md), [แก้ปฏิทิน](changing-events.md),
[Sync ต่อ account](../sync/account-sync.md)

เมื่อไร account ถามอะไร ตามลำดับไหน เป็นเรื่องของ state machine ใน [รอบของ sync](sync-passes.md); หน้านี้คือสิ่งที่ถาม
service, สิ่งที่คำตอบทำกับ store และใครเดินมันใน app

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
- **`Job` + `run`** (`ore_sync::calendar::job`) — งานหนึ่งชิ้นบน worker ของ account: `List { since }` (สิ่งที่เปลี่ยนในรายชื่อหลัง
  token นั้น หรือรายชื่อทั้งหมด + สีและค่าตั้งเมื่อไม่มี; service ที่ไม่ให้สีหรือค่าตั้งแต่ยังตอบอยู่ = คงของเดิม ไม่ทำให้รายชื่อล้ม), `Perform(calls)` (ทีละคำขอ:
  `Gone`/`Trouble`/`Refused` เป็น `Outcome` ของคำขอนั้น; ที่ service ล้มกับมันเป็น `Unreachable` และคำขอถัดไปบอกว่า service ยังอยู่
  ไหม — `ore_sync::reach` ตัวเดียวกับของเมล: ตอบ = คำขอเดียวที่ล้มไม่ถ่วงที่เหลือและ account ไม่พัก, ล้มสองอันติดกันหรือถูกปฏิเสธแบบที่
  หยุดทุกอย่าง (ขอถี่ไป, sign in) = ที่เหลือไม่ถูกถามรอบนี้),
  `Read { calendar, read, page }`, `Subscribe { remote }` → `Done` (`Subscribed { remote, result }`), `Busy { query }` → `Done::Busy
  { query, result }`; `Job::failed(error)` =
  ผลเมื่อไม่มี worker ทำได้
- **`Syncing`** (`ore_sync::calendar::syncing`) — ระหว่าง state machine กับ `CalendarStore` เหมือน `Syncing` ของเมล: `wake(now)`
  (คำขอถึงเวลา, full pass ถึงเวลา, หยุดพักจบ), `handle(event)` ทำสิ่งที่ step ขอกับ store (`hurry` คำขอที่รอ, token ของรายชื่อ,
  `claim`, read ของ listing — ครั้งแรกของการอ่านทั้งหมด ทั้งหลังมองสัปดาห์รอบวันนี้ (`Glimpsed` → `Rereading` จาก `HORIZON`:
  event ที่ถูกลบระหว่างนั้นไม่มี token ไหนบอก) และหลัง token หมด เรียก `begin_rereading`) แล้วคืน `Job`, `finished(done)` เอาผลลง
  store (`apply_calendar_list` + สี + ค่าตั้ง, `apply_events` + listing ถัดไป, `answer` → `Setback` ใน `Turn` ให้ app เขียน
  notice) แล้วคืน job ถัดไป; token หมดอายุ (`Expired`) = อ่านใหม่ทั้งหมดจาก `HORIZON`; `next_wake` บอกเวลาที่ต้องปลุก.
  `Syncing::restarted` = worker ใหม่แทนตัวที่หยุดเอง: อ่านก่อนส่งคำขอ ([รอบของ sync](sync-passes.md)).
  รายชื่อทั้งหมด สีและค่าตั้งอ่านด้วยกันในรอบแรก, เมื่อผู้ใช้สั่งหรือ sign in ใหม่, เมื่อนาฬิกาถูกตั้งถอย และทุก `WHOLE_EVERY` (1 ชั่วโมง)
  รอบที่เหลืออ่านแค่สิ่งที่เปลี่ยน: token ของรายชื่อไม่บอกสิทธิ์หรือชื่อที่เจ้าของปฏิทินเปลี่ยน. `see(store, window, now)` = ผู้ใช้เห็น
  `window` ของปฏิทินที่แสดง (`to_read` ∩ `is_shown`): ปฏิทินที่ยังไม่เคยอ่านได้ `Shown` (เว้นที่ full pass ก่อนอ่านไม่ได้ ซึ่งรอ
  รอบหน้า) และทุกปฏิทินได้ `LookBack` ของสิ่งที่ `Past::wanted` ให้ (ลบที่ `looking_back` อ่านอยู่); `Past` ของ `Syncing` จดเมื่อ
  `Past` read จบ. `search(store, words, now)` = ทุกปฏิทินที่แสดง ×
  ทุกคำ เป็น `Search` ใหม่ (แทนอันก่อน), `searched(words)` บอกผลเมื่อคำตรงกัน; event ที่เจอลง store ด้วย `apply_events` แบบ
  read อื่น ๆ (ไม่เปลี่ยน listing) การค้นในเครื่องจึงเจอมันทันที. `add(store, id, now)` = ผู้ใช้ขอปฏิทินนั้น (`Adding` ใหม่ +
  `Subscribe`); ปฏิทินที่ service ให้ลง store ด้วย `CalendarStore::take_added` (จับคู่กับแถวในรายชื่อแบบ `apply_calendar_list`
  และทิ้งคำขอเอาออกจากรายชื่อที่ยังรออยู่ของมัน: ผู้ใช้อยากได้มันแล้ว และ service มีมันแล้ว); `take_added()` ให้การเพิ่มที่จบ
  (ID, `Ok(calendar)` หรือเหตุผล). `find_busy(store, query, now)` = ผู้ใช้ถามเวลาว่าง (`Finding` ใหม่แทนอันก่อน + `FindBusy`),
  `take_busy()` ให้คำตอบเมื่อจบ ครั้งเดียว; `give_up(why)` จบทุกอย่างที่ยังรออยู่ (การเพิ่มและคำถาม) เมื่อ line ของ account หยุด
- **`demo::DemoCalendar`** — service ของปฏิทินใน memory ของ account demo และของ test (`DemoCalendarSession` เป็น
  `CalendarSession` ตัวจริง: ทุกอย่างเหนือ session ทำงานเหมือนกับ Google). การเปลี่ยนทุกครั้งได้ version ถัดไป token = version
  (`Changes` ให้ event ที่เปลี่ยนตามที่เป็นตอนนี้ + id ที่ถูกลบ; token ก่อน `expire_tokens` หรือที่ไม่เคยให้ = `Expired`); อ่าน
  หน้าเดียวจบ, รายชื่อให้ทั้งหมดทุกครั้ง. คำขอทำงาน**เหมือน session ของ Google** ไม่งั้นสิ่งที่ลองกับ demo ไม่บอก
  อะไรเรื่องของจริง: ทำงานของคำขอบนสำเนาของ service เอง (`ore_calendar::store::made_over`, กฎเดียวกับที่ store แสดงก่อนคำตอบ)
  ไม่ใช่เก็บแถวที่มากับ call — field ที่เครื่องอื่นเปลี่ยนระหว่างนั้นจึงอยู่; สิ่งที่คำขอชี้ไม่อยู่แล้ว = `Gone`, ปฏิทินที่จะวาง event ไม่อยู่
  = `Refused` (event อยู่ที่เดิม), สิ่งที่ครั้งก่อนทำไปแล้วแต่คำตอบหาย (create, move) = สำเนาที่มันทิ้งไว้. แถวที่ไป (event เดี่ยว, series กับ
  instance ของมัน, instance ที่ series ที่เปลี่ยนไม่วางแล้ว) ถูกเก็บไว้ข้าง ๆ และบอกด้วย id ของมันเองอย่างเดียวว่าหายไป; restore ปลุก
  สำเนานั้นด้วยสถานะเดิม. instance ที่ยกเลิกอยู่เป็นแถวยกเลิกตราบที่ series วางมัน, call ที่ขอ (Pending) = Google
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
    ที่ผู้ใช้ไม่อยู่จึงเห็น "วันนี้" ใหม่ทันทีที่กลับมา ไม่ใช่อีกหลายนาที); ทุก poll ขณะครึ่งปฏิทินแสดง ถ้าสิ่งที่ผู้ใช้เห็น (`Seen`: `reading_window`
    ของหน้า และปฏิทินที่แสดง) เปลี่ยนจากที่ขอครั้งก่อน หรือ full pass ของ account ใดจบหลังจากนั้น (`synced_at`) → `see` ทุก
    account (`see_in_calendars`) — ไม่ใช่ทุก frame: ช่วงที่อ่านไม่ได้จึงไม่ถูกขอรัว แต่หน้าเก่าที่ว่างเพราะไม่มีเครือข่ายเติมเองเมื่อกลับมาต่อได้
    โดยผู้ใช้ไม่ต้องเลื่อนหน้า; สลับไปเมลลืมสิ่งที่ขอแล้ว กลับมาจึงขออีกครั้ง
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
    go."), ไม่ถูกบันทึก (บอกชื่อ event ให้เปิดไป Try Again หรือ Discard), kind ที่ account เก็บไม่ได้ (ไม่เสนออีก), ถูกปฏิเสธ (คำตาม `Work`: "refused to delete an
    event, so it’s back." …; หลายอันรวมเป็นจำนวน)
  - worker ที่หยุดเอง → บอกผู้ใช้ ("Ore stopped keeping …’s calendars up to date …"), account อยู่ใน `stopped` จน Get Mail;
    คำขอที่ถามไปแล้วแต่คำตอบไม่มีวันมา (worker หยุดกลาง `Perform`) กลับไปรอ (`store.lose_answers` = `Unreachable`; call
    ครั้งหน้าบอก `reached` ให้ดูก่อนว่าทำไปแล้วหรือยัง) และ Get Mail ถามมันใหม่ — ไม่งั้นมันค้าง `Asked` จนปิด Ore.
    worker ที่มาแทนเริ่มจาก `restarted`: อ่านก่อนแล้วค่อยส่งการแก้ เพราะการแก้นั้นอาจเป็นสิ่งที่หยุดอันก่อน;
    `is_settled` รอจนไม่มีปฏิทินไหนอยู่ระหว่าง pass
