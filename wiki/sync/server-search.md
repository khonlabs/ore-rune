---
sources:
  - crates/ore-core/src/server_search.rs
  - crates/ore-sync/src/searching.rs
  - features/message-list/src/servers.rs
  - apps/desktop/src/app/sync/searching.rs
---

# ค้นบน server (`ore_core::server_search`, `message-list/servers`, `app/sync/searching`)

เมลที่ sync ยังไม่เคยนำมา (เก่ากว่าที่อ่านครั้งแรก) หาเจอได้แค่บน server: store แสดงสิ่งที่มันหาเจอเองทันที แล้วถาม server ของทุก
account ที่การค้นไปถึงข้าง ๆ กัน; hit ที่ Ore ไม่มีถูก list และเก็บไว้ตั้งแต่นั้น (ค้นครั้งหน้าเจอที่นี่เลย แม้ server ไปไม่ถึง)

- **domain (`ore_core::server_search`)** — `ServerSearch` = หน้าหนึ่งที่ขอ session ของ account: query, `SearchArea` (`AllMail`
  ไม่รวม Trash/Junk | `Anywhere` | `Mailboxes(ids)`), mailbox ของ account, cursor ของ sync ทุก scope (เมลบน server ที่เลยตรงนั้นคือ
  เมลใหม่: การค้นปล่อยให้ sync เว้นแต่ sync ของ server นั้นบอกได้ทีหลังว่าฉบับที่มีอยู่แล้วเพิ่งมา — `came`: Gmail, Outlook), `known` (ชื่อเมลที่ Ore มี: hit พวกนี้ฟรี ไม่ list ซ้ำ), `after` (หน้าก่อนจบที่ไหน),
  `limit` (`PAGE` = 25 hit ใหม่ต่อ part), `now` + `tz` ของวันที่ใน query
  - session ตอบทีละ part ที่ server ค้นแยกกัน (IMAP: ทีละ mailbox, demo: ทั้ง account) เป็น `SearchHits` (hit ทั้งหมดของ part
    ใหม่สุดก่อน + header ของที่ Ore ไม่มี เป็น change set ที่ไม่มี cursor: ไม่ขยับ scope ไหน และไม่ "มาถึง" — ไม่ notify) แล้วจบหน้า
    ด้วย `SearchPage` (`next`: `SearchToken` ของหน้าถัดไป, `frontier`: แต่ละ part ที่ยังมีอีกดูย้อนไปถึงไหน — `Reached::Hit` hit เก่าสุดของหน้า
    หรือ `Reached::Mail` เวลาของฉบับสุดท้ายที่ดู เมื่อ session ต้องคัดสิ่งที่ server เจออีกชั้น (ไฟล์บน IMAP) จึงดูไปไกลได้โดยไม่มี hit)
  - `Search` (state machine ของการค้นทั้งชุด, เลข `number` แยกคำตอบของการค้นก่อนหน้า) ถือ `Part` ต่อ account:
    `Reading { after, frontier }` | `More { next, frontier }` | `Done` | `Failed { why, after, frontier }`; `step(&mut Search, Event)
    -> Vec<Ask>`: `Found` (hit ที่เก็บแล้ว เรียงตามที่มา ไม่ซ้ำ) / `Ended` / `Failed` มีผลเฉพาะ part ที่กำลังอ่าน, `More { again }`
    ให้ทุก part ที่มีอีกอ่านหน้าถัดไป (`again`: ที่ล้มอ่านหน้าเดิมอีกครั้ง), `Gone(account)` ทิ้ง part นั้น
  - **frontier** — เมลที่เก่ากว่า frontier ใหม่สุดของ part ที่ยังมีอีก/กำลังอ่าน (`Search::frontier`) ยังไม่แสดง: server อาจมี hit
    ใหม่กว่านั้นที่ยังไม่มีหน้าไหนไปถึง แสดงไปก่อนหน้าถัดไปก็จะแทรกกลางแถวที่เห็นแล้ว; part ที่กำลังอ่านถือ frontier ของหน้าก่อน
    จนหน้านี้มา (ปล่อยระหว่างนั้นแถวเก่าจะโผล่แล้วหายอีก); part ที่ล้มหรือหมดแล้วไม่กั้น
- **store** — `search_area(account, query, scope)` = ที่ที่ server ของ account ค้นแบบเดียวกับที่ store ค้นเอง (`in:` ก่อน แล้ว
  scope; Flagged = All Mail + `is:flagged`; `label:`/`in:` ที่ไม่ใช่ role = mailbox Custom ของ account ที่ `search::names` ตรง
(ชื่อหรือ path, ไม่สนตัวพิมพ์, เว้นวรรค `/` `_` พิมพ์เป็น `-` แบบ Gmail); `larger:`/`smaller:` ส่งเป็น bytes
(IMAP `LARGER`/`SMALLER`, Gmail `larger:`/`smaller:`, Outlook KQL `size:a..b`); store ตัดสินเองเมื่อรู้ขนาด — hit ของ server
ที่ยังไม่รู้ขนาดผ่าน (`Matcher::admits`), เมลในเครื่องที่ไม่รู้ขนาดมีแค่ขนาดของไฟล์ให้ตัดสิน (ดู [ค้นหา](../mail/search.md));
คำธรรมดาหาในที่เดียวกับที่ store หา เท่าที่ server ทำได้: Gmail หาในชื่อไฟล์เองอยู่แล้ว, Outlook ต้องขอเพิ่ม (ดู [Outlook](outlook-reading.md)), IMAP `TEXT`
แล้วแต่ server ว่าจะหาใน header ของ part ไหม; None เมื่อ account ไม่มีที่ให้ค้น เช่น `in:sent`
ที่ไม่มี Sent บน server หรือ label ที่ไม่มี);
  query ที่ส่งมีเฉพาะสิ่งที่ server นั้นตัดสินได้ (`asked_of`): หมวดเฉพาะ server ที่จัดเมลเอง (`Provider::sorts_mail`: Gmail ทั้งสองทาง),
  importance เฉพาะ server แบบนั้นที่มี mailbox Important, ไม่ส่ง muted; hit ที่ได้มา store ตัดสินซ้ำด้วย query เต็ม (`stands`). None ด้วยเมื่อ
  ไม่มี server ไหนมีของที่ตรง (`is:muted`, `in:snoozed`, `is:important` ใน account ที่ไม่ทำเครื่องหมาย) หรือตัดแล้วไม่เหลืออะไรให้ถาม
  (`category:` ล้วนกับ IMAP/Outlook); `list:` เป็น Gmail `list:`, IMAP `HEADER LIST-ID`, Outlook ค้นไม่ได้ → `Refused`;
  `server_search(…)` ประกอบ `ServerSearch`; `take_hits(account, cursors, hits)` เก็บ header ของฉบับที่ยังไม่มี (`take_found`, ดู
  เมลที่อาจไม่ตรงกับ server; `cursors` = ที่ sync อ่านถึงตอนถาม) (change set ที่ชื่อ mailbox ไม่รู้จักถูกปฏิเสธ
  แบบ sync) คืน id ตามลำดับที่ server ให้; `search_frontier` = เวลาใหม่สุดใน frontier ของหน้า;
  `search(…, ServerHits { hits, frontier })` รวม hit ของ server ที่ยังอยู่ในที่ที่ค้นและผ่านสิ่งที่ store ตัดสินเองได้
  (`Matcher::admits`: ยังไม่อ่าน, flag, ไฟล์, วันที่ — คำเป็นเรื่องของ server) กับผลของมันเอง ไม่เอาที่เก่ากว่า frontier
- **`Session::search(search, found)`** — หน้าหนึ่ง ใหม่สุดก่อน ไม่เปลี่ยนอะไรบน server; query ที่ server ค้นไม่ได้ → `Refused`
  - Gmail กับ Outlook (`ore_sync::searching`): สอง service นี้ให้ hit ใหม่สุดก่อนทีละหน้าของมันเอง จึงแบ่งหน้าด้วยกฎเดียวกัน — ไล่หน้าของ
    service ไปจนครบ `limit` ฉบับที่ Ore ไม่มี (ที่มีแล้วไม่นับ และไม่ list ซ้ำ), token จำต่อ part ว่าอยู่หน้าไหนของ service และครอบไปแล้วกี่
    ฉบับในหน้านั้น นับฉบับที่ไม่ใช่ hit ด้วย (Outlook คัดเองอีกชั้น: อ่านหรือไม่เปลี่ยนได้ระหว่างหน้า). token อยู่แค่ใน memory ไม่เคยลงดิสก์
  - IMAP: ดู [IMAP › ค้น](imap.md); demo: `DemoServer` ค้นเองแบบง่าย ๆ (ไม่ใช้ matcher ของ Ore — แบบที่ server จริงมีของมันเอง):
    คำอยู่ใน header, ชื่อไฟล์ หรือคำของ body (ไม่สนตัวพิมพ์), ไม่รวม Trash/Junk เว้นแต่ `Anywhere`, หน้าละ `limit` hit ใหม่ ใหม่สุดก่อน,
    token = hit สุดท้ายที่หน้าครอบ `<วินาที> <ชื่อ>`; เมลที่เปลี่ยนหลัง version ที่ sync อ่านถึงซึ่ง Ore ไม่มีปล่อยให้ sync;
    token อ่านไม่ออก → `Garbled`
- **app (`app/sync/searching`)** — `Searching`: การค้นปัจจุบัน + worker ค้นต่อ account (`Searcher`: session ของมันเอง จาก
  `Servers::session` ตัวที่สาม, `stream("ore-search", …)` ส่งทุก part ทันทีที่อ่านได้ แล้วปลุกหน้าต่าง)
  - `search_servers(Some((query, scope)))` → `Search::start` กับ account ที่ Ore sync อยู่ซึ่ง `search_area` ไม่ใช่ None แล้วขอหน้าแรก;
    `None` ทิ้งการค้น; `more_results(again)` → `Event::More`
  - ขอแต่ละหน้า (`ask_page`): account รอ sign in → ล้มทันทีด้วยเหตุผลนั้น (ไม่ส่งรหัสที่ server ปฏิเสธซ้ำ), ไม่มีที่ให้ค้นแล้ว →
    `Gone`, worker ส่งไม่ถึง → ทิ้ง worker แล้วล้ม (ขอครั้งหน้าเริ่มใหม่)
  - ทุก poll (`take_search_answers`): part → `take_hits` → `Found` (คำตอบของการค้นก่อนหน้าก็เก็บ แต่ไม่ขยับการค้นไหน);
    จบหน้า → `Ended` พร้อม frontier จาก `search_frontier`; account ที่ถูกลบ → `Gone`; ไม่นับว่า idle จนไม่มีหน้าค้างอยู่
- **list (`features/message-list/src/servers.rs`)** — `MessageListHost::{can_search_servers, server_search, search_servers,
  more_results}`; การค้นของ server เป็นของผลที่แสดงอยู่เมื่อ `is_for(query, area)` เท่านั้น
  - **ถามเมื่อไร** — พิมพ์: รอให้หยุดพิมพ์ 0.8 s (`PAUSE`, `servers_due` บนนาฬิกาของหน้าต่าง, app ปลุกด้วย `SEARCH_DUE` ที่
    `next_due`) เฉพาะเมื่อมี server ให้ถามและคำค้นเจาะจงพอ (`is_specific_enough_for_server`: คำยาว ≥ 3 ตัว หรือ filter ล้วน);
    Return / `search_for` / ปุ่ม "Search on Server" ถามทันที (ถามแล้วและมีที่ล้ม → ขอที่ล้มอีกครั้ง); เปลี่ยน "Search in" ถามใหม่
    ทันที; ล้างช่อง / จบการค้น → `search_servers(None)`
  - **หน้าถัดไป** — มาเอง (`more_results(false)`) เมื่อผลค้นใกล้ท้ายแบบ Load Older (`near_end`, `AHEAD` ร่วมกัน), server มีอีก,
    ไม่มีที่กำลังอ่าน และไม่มีที่ล้ม
  - **แถวท้าย** (key `message-search-servers`) — spinner + "Searching {A, B and C}…" ระหว่างอ่าน, "Loading more results"
    ระหว่างที่หน้าถัดไปจะมาเอง, ล้ม → เหตุผลต่อ account + ปุ่ม "More Results" (มีอีกด้วย) หรือ "Try Again" (key
    `message-search-again`), ไม่มี account ไหนมีที่ให้ค้น → บอกว่าแสดงแค่เมลในเครื่อง; ยังไม่ได้ถามและไม่มีอะไรรอ → ปุ่ม
    "Search on Server" (key `message-search-on-server`)
  - **ว่าง** — "Searching…" ระหว่างรอถามหรือ server ยังให้ต่อได้; แล้ว "No Results" พร้อมเหตุผลของที่ล้ม/ไม่มีที่ค้น และปุ่มเดียวกัน
  - ข้อความ: ไปไม่ถึง → "Couldn’t reach {name}. Showing mail on this computer."; ให้ช้าลง → "{name} asked Ore to slow down. Try
    again in a minute."; sign in → "Sign in to {name} again to search its server."; ปฏิเสธ → "{name} can’t search for this on its
    server. {why}"; อ่านไม่ออก → "Couldn’t search {name}: {why}"
- scene: `server-search` (ค้น "ledger" ใน demo account: hit เก่าที่มีแค่บน server), `server-search-failed` (server ไปไม่ถึง)
