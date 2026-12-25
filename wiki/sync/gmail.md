---
sources:
  - crates/ore-sync/src/gmail.rs
  - crates/ore-sync/src/google.rs
  - crates/ore-sync/src/quota.rs
---

# Gmail ผ่าน Gmail API (`ore_sync::gmail`)

เกี่ยวข้อง: [Sync ต่อ account](account-sync.md), [Gmail ผ่าน IMAP](gmail-imap.md), [สิ่งที่ยังต้องถาม Gmail จริง](gmail-unknowns.md),
[Sign in ผ่านเว็บ](../accounts/web-sign-in.md)

- **`gmail::GmailSession`** — account บน Gmail ผ่าน Gmail API (`GmailAccount::new(http, tokens, timer, address)` → `session()` +
  `transport()` + `watch()` ที่ใช้ access token ชุดเดียวกันและ quota ชุดเดียวกัน) ขอผ่าน `google::Google` ที่ Gmail กับ Google
  Calendar ใช้ร่วมกัน:
  ทุก request มี bearer token, 401 → `AccessTokens::rejected` แล้วขออีกครั้ง; 403 ที่ไม่อนุญาต (ด้านล่าง) ขออีกครั้งด้วย token ใหม่
  เฉพาะเมื่อผู้ใช้ sign in ใหม่หลังได้ token นั้นมา (`AccessTokens::renewed_since`: refresh token ที่เก็บตอนนี้ไม่ใช่ตัวที่แลก
  token นั้นมา — token เดิมของการ sign in ก่อนหน้าไม่มีสิ่งที่เพิ่งอนุญาต); คำขอที่ถูกปฏิเสธไม่ได้ทำ ขออีกครั้งจึงทำอย่างมาก
  ครั้งเดียว; 404 = ไม่มี (ให้ผู้เรียกตีความ), 401 และ 403
  `insufficientPermissions` / `ACCESS_TOKEN_SCOPE_INSUFFICIENT` (ใน `errors` หรือ `details`) หรือที่ไม่ให้ Ore เข้า account เลย
  (`SHUT_OUT`: ผู้ดูแล domain, API ที่ไม่เปิดให้ client) → `SignInRefused`, 429/403
  จำกัดอัตรา → `RateLimited`, 408/5xx → `Unavailable`, 413 → `Refused` (ใหญ่เกิน), ที่เหลือ → `Refused` ด้วยข้อความของ Google
  เฉพาะเมื่ออ่านเหตุผลของ API ออก ไม่งั้น `Unavailable`; หน้าเว็บที่มาแทนคำตอบ (`is_page`: proxy, network ที่ต้อง sign in) →
  `Unavailable` ไม่ว่า status ใด — การปฏิเสธทำให้สิ่งที่ผู้ใช้ทำถูกถอน จึงต้องเป็นคำของ API เอง — ทุกข้อความเป็นคำของ API
  ที่ขอ (`Service`: ชื่อ, สิ่งที่เข้าถึง, สิ่งที่ผู้ใช้อนุญาต, `Budget`); การอ่านหลายฉบับเป็น `multipart/mixed` batch ทีละ 20
  จับคู่คำตอบด้วย Content-ID, ฉบับที่ได้ 401 ขอเดี่ยวอีกครั้ง (แลก token), ถูกจำกัดอัตราขออีกครั้งเป็น batch ของมันเอง
  หลัง account รอ (รวมไม่เกิน `TRIES` รอบ), 5xx ของฉบับเดียวขออีกครั้งเดียวโดยไม่ให้ account รอ: Gmail บรรยายฉบับนั้นไม่ได้
  ไม่ใช่ถูกขอเร็วเกิน (`gmail::api`, `gmail::batch`). batch มีแต่ GET (`batch::Item` เป็นการอ่านเท่านั้น):
  Gmail ทำ request ใน batch พร้อมกัน แต่ละฉบับเห็น account อย่างที่เป็นก่อนฉบับอื่น การเปลี่ยนที่ทำพร้อมกันจึงทับกันเอง
  (ดู `changing`)
  - quota (`quota`) — Google ให้แต่ละ account ใช้ได้กี่ unit ต่อนาที นับในนาทีที่เพิ่งผ่านไป (sliding window): Gmail 6,000
    unit (`messages.get` แบบ `full`/`raw` = 60, `minimal`/`metadata` = 20, `messages.list` = 5, `history.list` = 2,
    `messages.modify` = 5, `messages.batchModify` = 50, batch = ผลรวมของ request ข้างใน; ตาราง `gmail::api::cost`), Google Calendar 600 request; Ore ใช้ 9/10 (`Budget::under`). ทุก request ของ
    account จากทุก worker หักจาก `Quota` เดียว (`Arc` ใน `Google` ที่ clone ไปทุก session/transport/watch): ไม่มีที่ว่าง → รอบน
    worker ที่ขอ (`Timer::wait`) จนส่วนเก่าพ้นนาที. `Timer` บอกว่าผ่านไปนานเท่าไร ไม่ใช่กี่โมง (app ให้ `WorkerTimer`: `rune::time::now`):
    นาฬิกาที่ถูกตั้งย้อนจะทำให้ account รอเป็นชั่วโมง
    - ผู้ขอบอกว่าทำให้ใคร (`Priority`): ปกติของผู้ใช้; ที่ Ore อ่านเองและยาว (อ่านครั้งแรก, ช่องว่าง, survey, เมลที่สงสัย, history ที่ดึงเกิน batch เดียว)
      ขอผ่าน `Api::in_background` ซึ่งไปได้เฉพาะเมื่อใช้ไปไม่เกินสองในสาม: เมลที่เปิดและเมลใหม่จึงมีที่ว่างทันทีแม้ Ore กำลังไล่อ่านหลายสัปดาห์.
      การดึงล่วงหน้านับเป็นของผู้ใช้ เพราะเมลที่ผู้ใช้เปิดต่อจากนั้นรอ worker เดียวกัน (และมีไม่กี่ฉบับ)
    - ที่รออยู่ไปตามตา: ของผู้ใช้ก่อน แล้วตามลำดับที่ขอ; ที่ขอทีหลังแซงได้เฉพาะเมื่อมีที่ว่างพอสำหรับที่รอก่อนมันด้วย batch ใหญ่จึงไม่ต้องรอ request
      เล็ก ๆ ที่ลงช่องได้เรื่อย ๆ
    - ข้อจำกัด: worker ของ sync รอ quota อยู่กลาง batch → สิ่งที่ผู้ใช้ทำตอนนั้นส่งหลัง batch นั้น (ไม่เกินราวหนึ่งนาที)
    - ถูกปฏิเสธเพราะขอเร็วเกิน (429, 403 `rateLimitExceeded`/`userRateLimitExceeded`…) ทั้งที่คุมแล้ว (copy อื่นของ Ore ใช้ quota เดียวกัน)
      → ทุก request ของ account รอ 1 วินาที เท่าตัวทุกครั้งที่ติดกัน (สูงสุด 64 วิ + เศษวินาทีตามเวลาที่ถูกปฏิเสธ), request ที่ส่งไปก่อน
      ช่วงรอไม่เพิ่มมัน, request ที่ส่งหลังจากนั้นแล้วผ่าน → เลิกรอ (state machine `quota::step`: `Standing::Clear` / `Held`); request ที่ถูก
      ปฏิเสธขออีกครั้งหลังรอ รวมไม่เกิน `TRIES` (6) ครั้ง แล้วจึงเป็น `RateLimited` ให้ account หยุดพัก
  - label (`labels`) — place ของ Gmail (Inbox, Important, Sent, Drafts, Spam, Trash) + label ของผู้ใช้ (ซ้อนด้วย `/`) เป็น mailbox
    ตาม id, Starred เป็น Flagged (ไม่อยู่ใน mailbox ของเมล: เป็น flag), All Mail ได้ id ของ Ore เอง (`ore:all-mail`, Gmail ไม่มี
    label นี้); Unread/Starred/Drafts → flag; category (`CATEGORY_PERSONAL/PROMOTIONS/SOCIAL/UPDATES/FORUMS`) ไม่เป็น mailbox แต่เป็น
    `Header::category` ของเมลแทนที่ Ore เดา (`categories::of`; ไม่มี label หมวด = Primary, ไม่เดา); mark อื่นของ Gmail ไม่นับ.
    ข้อความที่มี label `CHAT` (แชตเก่าของ Google) ไม่ใช่เมล: ที่ใดที่ list id ล้วน ขอรายการของ label นั้นมาตัดออก (`messages::chats`)
    และฉบับที่บรรยายมาแล้วมี label นั้นนับเป็นไม่มี (`Listed::missing`). `Labels` ถือรายการ
    label ของ session: อ่านครั้งแรกที่ต้องใช้, ใหม่ทุก `mailboxes` และเมื่อเมลเอ่ยถึง label ที่ไม่เคยได้ยิน (`placing` → `Places`); ที่ยังไม่
    อยู่ในรายการหลังถามแล้ว = ถูกลบไปแล้ว: ไม่ file อะไร และไม่ถามถึงอีก (Gmail ยังเอ่ยชื่อ label ที่ลบแล้วใน history)
  - cursor (`cursor`) — `gmail2:<history>:<ms ของฉบับเก่าสุด|->:<ที่เหลือ>[:<id ที่ Gmail บรรยายไม่ได้>,…]`; ที่เหลือ (`Left`): `0` =
    ไม่มี อ่าน history ต่อ, `<n>` = การอ่านครั้งแรกเหลืออีก n ฉบับ, `gap@<ms|->` = เมลที่มาระหว่างที่ Gmail ไม่เก็บ history เหลือตั้งแต่เวลานั้นลงไป;
    `gmail1:` (จากก่อน Ore อ่านหมวดของ Gmail) → sync ครั้งถัดไปถามหมวดของเมลที่มีทั้งหมดครั้งเดียว (`categories::sorted`: list ทีละหมวดด้วย
    `labelIds`, ที่ไม่อยู่ในหมวดไหน = Primary) ไปพร้อม history แล้วเขียน `gmail2:`; cursor ที่ session นี้ไม่ได้เขียน → reset แล้วอ่านใหม่ (ที่เดียว
    ที่ Gmail reset)
  - อ่าน (`reading`) — scope เดียว `SyncScope::Account`. ครั้งแรกจด history id ของ profile ก่อน แล้ว list ใหม่สุดก่อน
    (`includeSpamTrash`) จนครบ 200 (`Reading::On { more }`): 20 ฉบับแรกเท่าที่ batch เดียวบรรยายได้ เพราะหน้าต่างว่างอยู่จนกว่าจะมา แล้วต่อให้จบทีละ 50
    (`next_step`) ซึ่งโควตาให้ไปได้ในนาทีเดียว ที่เหลือรอนาทีถัดไป; ต่อจากนั้นอ่าน history ทุกหน้าตั้งแต่ cursor แล้วพับรวมเป็นผลสุดท้ายทีเดียว
    (`history::Fold`) — เมลไม่เคยแสดงสถานะที่ history แค่ผ่านไป ซึ่งจะทิ้งการเปลี่ยนที่ผู้ใช้รอขออยู่หรือจบ snooze
    - `messagesAdded` → `came` และดึงถ้า Ore ต้องการ (`SyncState::wants`), `messagesDeleted` → `vanished`,
      `labelsAdded`/`labelsRemoved` ของเมลที่มี → `ChangeSet::changed` จาก `labelIds` ของ record นั้น (record สุดท้ายของแต่ละ label
      ชนะ), หมวดเปลี่ยนหรือหลุดจาก DRAFT (ส่งแล้ว) → ดึงทั้งฉบับด้วย, ของเมลที่ไม่มี → ดึงเมื่อถูก file ใหม่ ติดดาว หรือออกจาก Spam/Trash.
      Google รับประกันแค่ id ของเมลใน record กับ `labelIds` ที่เปลี่ยน ไม่รับประกัน label ทั้งหมดของเมล จึงขอเฉพาะที่รับประกัน (`HISTORY_FIELDS`);
      record ที่เอ่ยแค่ชื่อเมล (`messages`) ไม่บอกว่าเกิดอะไร (`Record::untold`) → ดึงทั้งฉบับตามที่เป็นตอนนี้
    - `came` = ที่ history บอกว่ามา กับที่ดึงมาแล้วพบว่า Gmail ได้รับหลัง `Progress::new_since` (`new_to`; ไม่นับที่ลบถาวรที่นี่แล้วถูกเอากลับมา):
      history ที่ตกหล่นหรือบอกไม่ครบจึงไม่ทำให้เมลใหม่เงียบ
    - เมลที่ต้องดึงเกิน 50 (`Fold::batch`) — ที่เพิ่งมาไปก่อน ใหม่สุดก่อน แล้วจึงที่เหลือตามลำดับ record: archive พันฉบับบนมือถือไม่กันเมลใหม่.
      ที่เหลือใหม่แค่ไหนอยู่ใน `all_since` (`Cursor::all_since`; ไม่รู้เมื่อที่เพิ่งมายังเหลือ).
      ที่เพิ่งมายังเหลือ → cursor อยู่ที่เดิม, ไม่งั้นตัดที่ขอบ record แล้วอ่านต่อ (`more`); การเปลี่ยนของเมลที่มีลงทั้งหมดทันที
      ชุดที่ Gmail ไม่มีแล้วทุกฉบับไม่นับเป็นชุด ดึงชุดถัดไปแทน (`list_on`): cursor ที่อยู่ที่เดิมจะเจอชุดเดิมอีกไม่รู้จบ
    - history ที่ Gmail ไม่เก็บแล้ว (404: ปิด Ore ไว้เกินราวสัปดาห์) → ตามให้ทัน (`catch_up`) ไม่ reset: จด history id ใหม่ก่อน แล้วถามว่าทั้ง
      account เป็นอย่างไร (`surveying::standings`) → ที่ file, flag, หมวดของทุกฉบับที่มี, ฉบับที่ไม่อยู่ในรายการ → `left_out` (หน้าของรายการเลื่อนได้
      ขณะเมลเปลี่ยน รายการเดียวจึงไม่พิสูจน์ว่าหาย: ถามด้วยชื่ออีกที), แล้วอ่าน history ต่อจากเลขที่จด. ที่มาระหว่างนั้น list ทีละ batch (`read_gap`: ถึงฉบับเก่าสุดที่อ่านย้อนไว้) เฉพาะครั้งที่ history ไม่มีอะไรใหม่ ช่องว่างยาวแค่ไหน
      จึงไม่กันเมลใหม่. เลขที่จดเท่ากับเลขปัจจุบันของ account แล้ว Gmail ยังตอบ
      404 = ไม่มีอะไรเปลี่ยน ไม่ใช่ขาดช่วงอีกรอบ — snooze, การปิดเสียง, เมลเก่าที่ Load Older มา และ
      body ที่ดาวน์โหลดแล้วอยู่ครบ
    - ยังไม่รู้: cursor ใหม่คือ `historyId` ของคำตอบหน้าแรก ไม่ใช่เลขของ record สุดท้าย (คำตอบที่ไม่มี record มีแต่เลขนี้). Google ไม่ได้บอกว่าเลขนี้
      วิ่งนำ record ที่ยังไม่ปรากฏได้หรือไม่; ถ้าได้ การเปลี่ยนนั้นจะถูกข้าม และมีแต่ survey ที่ตามเจอ. ตรวจได้กับ account จริงที่เมลเข้าถี่: จด
      เลขนี้คู่กับเลขของ record สุดท้าย แล้วดูว่าคำตอบครั้งต่อ ๆ ไปเมื่ออ่านจากเลขเก่ากว่ามี record ที่เลขต่ำกว่าเลขที่จดไว้แต่ไม่เคยเห็นหรือไม่
    - ฉบับที่ Gmail บรรยายไม่ได้ (5xx เฉพาะฉบับ, JSON ที่อ่านไม่ออก) ไม่กันฉบับอื่น: จำ id ไว้ใน cursor (`Failing { id, came }`) แล้วถามใหม่ทุก
      sync; ล้มทุกฉบับจากห้าขึ้นไป หรือค้างเกิน 50 = Gmail ล้มเอง → sync ล้มทั้งครั้ง. ในการอ่านครั้งแรกและ `older` ปล่อยให้ survey หา
    - `older` = list `before:` วินาทีของฉบับเก่าสุด (+1, ข้ามที่มีแล้ว) ทีละ 50; header จาก `format=full` ที่ขอเฉพาะ field ที่ list ใช้
      (`messages`: payload ไม่มี body → `listing::listed` แบบเดียวกับเมลที่อ่านทั้งฉบับ); `source` = `format=raw`
  - ทั้ง account เป็นอย่างไร (`surveying`) — id ของทุกเมล แล้ว id ใต้ label ที่บอกอะไร (place, flag, หมวด) ทีละ label
    (`messages::under`: `messages.list` + `labelIds`, 500 ต่อหน้า, 5 unit) ประกอบเป็น label ของแต่ละฉบับ → `Survey`; `lacking` = ที่ไม่มีที่นี่
    ซึ่งใหม่กว่าฉบับเก่าสุดที่อ่านย้อนถึง (`after:`) หรือติดดาว, ว่างขณะ cursor ยังมีที่เหลือให้ list; ไม่อ่านเมลสักฉบับ:
    10,000 ฉบับใช้ไม่กี่ร้อย unit
  - เปลี่ยน (`changing`) — `Call` หนึ่งเป็น `Relabel { add, remove }` (flag เป็น Unread/Starred, ที่เหลือ file เมล รวม Spam
    และ Trash ที่เป็น label ธรรมดา), Sent/Drafts/All Mail ไม่ส่ง (Gmail file เอง), `Refile::To` เอาออกจากทุก label ที่ file เมล
    นอกจากที่ย้ายไป, `DeleteForever` → draft ลบจริงด้วย `drafts.delete` (id ของ draft จาก `drafts.list` ครั้งเดียวต่อ call; scope `gmail.modify` ทำได้; ที่อยู่ใน Trash แล้วก็หาเจอ
    ด้วย `includeSpamTrash`), เมลอื่นเข้า Trash ออกจาก Spam และ Inbox (scope นั้นลบถาวรไม่ได้, Gmail ลบเองหลัง 30 วัน: `Deletion::Trashed`);
    ส่งเป็น request เดียวต่อ call: เมลเดียว `messages/{id}/modify`, หลายฉบับ `messages/batchModify` (ไม่เกิน 1,000 ฉบับต่อครั้ง)
    — ห้ามแยกเป็น request ต่อฉบับใน batch: Gmail ติด label ที่ conversation ด้วย และเอาออกจาก conversation เมื่อเมลฉบับสุดท้าย
    ที่มีมันเสียมันไป, request ที่ทำพร้อมกันแต่ละฉบับเห็นฉบับอื่นยังมี label อยู่ conversation จึงค้างใน Inbox ของ Gmail (ที่แสดง
    เป็น conversation) ทั้งที่ไม่มีเมลไหนอยู่ใน Inbox แล้ว; ทำซ้ำไม่เกินครั้งเดียว, Gmail ไม่เปลี่ยนชื่อเมล; เมลที่หาย: `modify`
    ได้ 404 → ข้าม, `batchModify` ถูกปฏิเสธ (404 / `Refused`) → ถามว่ายังมีฉบับไหน (`messages::held`, GET `minimal` ใน batch)
    แล้วขอใหม่กับฉบับที่ยังมี (ชุดเล็กลงทุกรอบ), ทุกฉบับยังอยู่ → คำปฏิเสธนั้น; ถูกปฏิเสธเพราะ label ที่ถูกลบไปแล้ว → list label ใหม่
    ตัดที่หายออกจาก `remove` แล้วขออีกครั้ง (label ที่จะ *ใส่* หายไป → ปฏิเสธตามเดิม); draft = upload `/drafts` เป็น draft ใหม่ทุก save
    (ไม่ใช้ `drafts.update`: Gmail ให้ message id ใหม่ทุกครั้งอยู่ดี, ต้องรู้ id ของ draft ซึ่งได้จาก `drafts.list` เท่านั้น, และมันเขียนทับสิ่งที่ผู้ใช้แก้จากที่อื่น),
    draft เดิมลบด้วย `DeleteForever`; Gmail ไม่รับ flag พร้อม draft (`Provider::flags_kept`: อ่านแล้ว ไม่ติดดาว) ดาวจึงขอทีหลังแบบการเปลี่ยนอื่น;
    reply และ forward (draft และที่ส่ง) ได้ `threadId` ของเมลต้นทาง (`rfc822msgid:` ของ In-Reply-To หรือตัวท้ายของ References, หาไม่เจอ → ของ References ก่อนหน้าทีเดียว
    `{…}` ไม่เกิน 20 อัน: เมลที่ตอบอาจถูกลบไปแล้ว)
  - send-as (`senders`) — `GET /settings/sendAs` (ได้ด้วย `gmail.modify`): ไม่มี entry หลัก → `Garbled`; ให้ทุก address
    ที่ Gmail verify แล้ว (`verificationStatus` ไม่ใช่ `pending`) โดย address ที่เมลใหม่ส่งจาก (`isDefault`) มาก่อน รวม address หลักด้วยเพราะมันมี
    `replyToAddress` ของตัวเองได้; ชื่อจาก `displayName` (trim) ยกเว้น address หลักที่ใช้ชื่อซึ่งผู้ใช้ตั้งให้ account ใน Ore,
    `treatAsAlias` (ไม่มี = จริง) → `is_own`; อ่านทุก `List` (`GmailSession::senders`); `confirm(api, from)` ก่อนส่งจาก address
    อื่นที่ไม่ใช่ของ account เอง (address หลัก Gmail ส่งได้เสมอ จึงไม่ถาม) อ่านรายการทุกครั้ง (เปลี่ยนได้ใน settings ของ Gmail): address
    ที่ไม่อยู่ในรายการหรือรอ verify → `Refused` พร้อมเหตุผลที่บอกว่าแก้ที่ไหน (Gmail จะส่งในนาม address หลักแทนเงียบ ๆ),
    รายการที่หยุดทุกอย่าง → error นั้น, ที่อ่านไม่ได้ด้วยเหตุอื่น → ส่งต่อ (ให้ Gmail ตัดสิน)
  - `GmailTransport` — `senders::confirm` ก่อน แล้ว upload `/messages/send` เป็นสำเนาของผู้ส่ง (`Built::senders_copy`: มี Bcc), Gmail เก็บใน Sent เอง (`file_sent` ไม่มี
    อะไรต้องทำ) ด้วย Message-ID ของ Gmail แทนของ Ore จึงคืน `id` ในคำตอบเป็นชื่อสำเนา (คำตอบอ่านไม่ออก = ไปแล้วแต่ไม่รู้ชื่อ); ไม่มีคำตอบหลังส่ง (`FetchError::Unanswered`) หรือ Gmail ล้มกลางทาง
    (5xx ที่ไม่ใช่ 503 หรือการจำกัดจำนวน) → `SendError::Uncertain` เพราะเมลอาจไปแล้ว, ต่อไม่ติดหรือ 503 → `TurnedBack(Unavailable)`
  - ค้น (`searching`) — `SearchQuery` เป็นคำค้นของ Gmail (กลุ่ม OR เป็น `{…}`, `-` = ไม่เอา, field, `is:unread`, `is:starred`,
    `has:attachment`, วันที่เป็นวินาทีใน time zone ของผู้ใช้); AllMail ทั้ง account ไม่รวม Spam/Trash, Anywhere รวม, Mailboxes
    ค้นทีละ label (`labelIds`) เป็น part ของตัวเอง ([แบ่งหน้า](server-search.md)แบบเดียวกับ Outlook); เมลที่มาหลัง history ที่ sync อ่านถึงก็เป็น hit: sync บอกทีหลังว่ามันมา (`came`)
  - `GmailWatch` (`watching`) — Gmail บอกการเปลี่ยนผ่าน Pub/Sub เท่านั้น (desktop app ไม่มี address ให้มันส่งมา) จึงถามเอง:
    ตาม `Pace` (`ask_on`) อ่าน history id ของ profile (`fields=historyId`, request เล็กเดียว) ถ้าเลยที่ session อ่านถึงหรือที่บอกไปแล้ว
    → ข่าวของ `SyncScope::Account` ครั้งเดียว (`Heard { read, told }` ที่ session กับ watch ของ account เดียวกันใช้ร่วม: session ขยับ `read`
    เมื่อ `sync` ได้ cursor ใหม่, `sync` ล้ม → ลืม `told` ข่าวเดิมจึงถูกบอกอีกครั้งแทนที่จะรอ full pass)
  - `testing::Gmail` (test เท่านั้น) — Gmail ใน memory หลัง `Http`: label, เมล (source, label, thread, เวลา), label ของแต่ละ
    conversation (`thread_labels`: ติดเมื่อเมลใดได้ label, ออกเมื่อเมลฉบับสุดท้ายที่มีเสียมันไป), history, draft, `modify`,
    `batchModify` (ฉบับใดไม่มี → 404 ทั้ง request), batch (แต่ละ request เห็นเมลอื่นอย่างก่อน batch: แบบที่แย่สุดของการทำ
    พร้อมกัน), คำค้น (`finding`), send-as (`send_as`), token server; เปลี่ยนแบบอุปกรณ์อื่น (`put`, `relabel`, `delete`,
    `forget_history`, `remove_label` ที่ history ไม่บอก, `leave_first_history_page_empty`; การเปลี่ยนใน `unsaid(…)` ไม่มี record, ใน `untold(…)`
    record เอ่ยแค่ชื่อเมล), `fail_with`,
    `cut_off`, `cut_off_uploads` (ตัดเฉพาะ upload), `fail_on` (ล้มเฉพาะเมลฉบับหนึ่ง), `pass_over` (รายการข้ามฉบับหนึ่ง); history ให้เฉพาะสิ่งที่ Google รับประกัน; `note(from)` = เมลที่ส่งได้จาก address นั้น
