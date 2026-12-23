---
sources:
  - crates/ore-core/src/adding.rs
  - crates/ore-sync/src/sign_in.rs
  - features/accounts/src
  - apps/desktop/src/app/signing_in.rs
---

# เพิ่ม account และ sign in ใหม่ (`ore_core::adding`, `ore_sync::sign_in`, `features/accounts`, `app/signing_in`)

เกี่ยวข้อง: [Accounts](accounts.md), [Sign in ผ่านเว็บ](web-sign-in.md), [รหัสผ่าน](passwords.md)

ไม่มีอะไรถูกเก็บจนกว่าการ sign in จะถูกรับ: sign in ก่อน แล้วจึงเก็บรหัส (หรือ refresh token) และเพิ่ม account

- **domain (`adding`)** — `read(&Entered, &MailStore) -> Result<Trial, Problem>`: iCloud Mail (`Kind::Icloud`, ชื่อและ
  ที่อยู่ `@icloud.com`/`@me.com`/`@mac.com` + app-specific password), Gmail (`Kind::Gmail`: ที่อยู่ใดก็ได้รวม Workspace + app
  password ที่ตัดช่องว่างออก, `Servers::gmail` = imap.gmail.com 993 / smtp.gmail.com 465 TLS ด้วยที่อยู่เต็ม, account ใหม่เป็น
  `Provider::GmailImap` + `Organization::Labels`) หรือ Other Mail Server (`Kind::Imap`: host, port,
  TLS/STARTTLS, username ของ IMAP และ SMTP); `Problem { field, why }` บอกช่องแรกที่ต้องแก้ (ที่อยู่เต็ม, ยังไม่มีใน Ore,
  host เป็นแค่ชื่อ server, port เป็นเลข port); `Trial` = server ที่จะลอง + username ที่ลองตามลำดับต่อ server (iCloud: IMAP ลองชื่อหน้า
  `@` ก่อน, SMTP ลองที่อยู่เต็มก่อน); `Trial::renewing(account)` ลอง server ที่ account ใช้อยู่ด้วย username ที่มันรับแล้ว;
  `Reconnection::of(account)` = ทางเดียวที่บอกว่า account sign in ใหม่อย่างไร: `Password(Trial)` หรือ `Web(Renewal)`, ไม่มีสำหรับ
  account ที่ไม่มีอะไรให้ Ore เก็บ (sheet, sidebar, Settings และ reader ใช้ตัวนี้ตัวเดียว);
  `Trial::account(id, servers)` = account ใหม่พร้อม username ที่ server รับ; `why_not(NotSignedIn)` = ประโยคที่บอกว่า server
  ไหนไม่รับเพราะอะไร (iCloud: เตือนเรื่อง app-specific password; Gmail: app password และ IMAP ที่ผู้ดูแล Workspace ปิดได้); `MailStore::fresh_account_id(random)` = id สุ่ม 63 bit ที่ไม่ซ้ำ
- **domain ของเว็บ (`adding::web`)** — `Service::Google | Microsoft` (`Service::of(provider)`: Gmail, Microsoft),
  `signed_in(id, provider, email, name)` = account ใหม่ (Gmail + `Organization::Labels` หรือ `Microsoft(Directory)` +
  `Folders`, ชื่อจาก service ไม่มีก็ใช้ชื่อหน้า `@`); `Directory::of_tenant(tenant)` = `Personal` เฉพาะ tenant ที่ account
  ส่วนตัวของ Microsoft ใช้ร่วมกัน, tenant อื่นหรือไม่รู้ → `Organization`; `already_in(store, email)` = account
  ที่มีอยู่แล้ว (รู้ได้หลัง sign in เท่านั้น เพราะ service เป็นคนบอกว่าใคร); `Renewal { service, account, email }` + `mismatch`
  (sign in เป็น account อื่น → ประโยคบอกให้ใช้ account ของมันเอง); `WebSignIn::Add(Service) | Renew(Renewal)` (`service`,
  `mismatch`); `Offer::Password(Kind) | Web(Service)`, `Offer::ALL` = iCloud
  Mail, Gmail, Outlook, Other Mail Server; `Offer::instead` = อีกทางเพิ่มเมลเดียวกัน (Gmail บนหน้า Google ↔ app password)
- **sign in (`ore_sync::sign_in`)** — IMAP ก่อนแล้ว SMTP, แต่ละ server ลองทีละ username: ถูกปฏิเสธ → username ถัดไป,
  อย่างอื่น (ไปไม่ถึง, คำตอบที่ไม่เข้าใจ) → จบเลยเพราะ username อื่นไม่ช่วย; connection ที่ sign in แล้ว LOGOUT/QUIT อย่างสุภาพ
  — worker ของ account ต่อเอง
- **sheet (`features/accounts`)** — `Sheet { state: Closed | Open(Box<Form>) }`; `Form` ถือ `purpose` (`Add(Offer)` |
  `Renew { account, trial }` | `SignInAgain(Renewal)`), ช่องที่กรอก และ `phase` (`Entering(Option<Said>)` | `SigningIn` |
  `InBrowser(Browser)`, `Browser` = `Opening` | `Opened(page)` | `Unopened { page, why }`); `step(&mut Sheet, Event) ->
  Effect`: `Add`/`Renew`/`Pick`/`Instead`/`Secure`/`Edited`/`Submitted`/`PageOpened`/`Cancel`/`SignedIn` → `None` |
  `SignIn(Attempt)` | `StopSigningIn`; `Attempt::Password { trial, password, renewing }` | `Web(WebSignIn)`. Gmail และ
  Outlook ไม่ถามอะไร: ปุ่ม Sign In with Google…/Microsoft… → `InBrowser(Opening)`, browser เปิดหน้าแล้ว → ลิงก์ Open
  Google’s/Microsoft’s Page Again, เปิดไม่ได้ →
  callout บอกเหตุผล + ลิงก์ให้เปิดเอง; ระหว่างรอ ตัวเลือกชนิดอื่นถูกปิด; `offers(host)` ตัด service ที่ host sign in ไม่ได้
  (`AccountsHost::signs_in_on`) ออกจากทั้ง sheet และ welcome แต่ให้ทางอื่นของมันแทนถ้ามี (Gmail → app password); segment ของ
  Gmail เป็นทางใดทางหนึ่ง (เลือก segment ซ้ำคงทางที่เลือกไว้), ลิงก์ Use an App Password Instead / Sign In with Google Instead
  (`Event::Instead`) สลับโดยเก็บสิ่งที่พิมพ์ไว้. หน้าตา (`sheet.rs`): body ทุกแบบเปิดด้วย guide — mark บน tile
  (`ore_ui::widgets::glyph_tile` ตัวเดียวกับของ welcome; `KEY` รหัส, `LOCK` หน้าของ service, `MAIL` server อื่น) ข้างหัวเรื่อง
  (วิธี sign in หรือ address ของ account ที่ต่ออายุ) + คำอธิบาย + ลิงก์ที่ช่วย (Create an App(-Specific) Password…, Open …’s
  Page Again); ต้นแถวปุ่มเป็นสิ่งที่รอระหว่างรอ ไม่งั้นลิงก์ Instead (ถ้ามี); body เลื่อนได้ (`body_scrollable`) ปุ่มอยู่กับที่
  เพราะ form ของ server อื่นสูงกว่าหน้าต่างเล็กสุด. Sign In/Save หรือ Return อ่าน form (`Form::read` ผ่าน `adding::read`) ก่อน step: ไม่ผ่าน →
  `Said::Field(problem)` ใต้ช่องนั้น, ผ่าน → `SigningIn` (ช่องรอ, Cancel = เลิกรอ); server ไม่รับ → `Said::Servers(why)` เหนือปุ่ม;
  แก้ช่องใดก็ล้างสิ่งที่บอกไว้; account ที่ถูกลบระหว่าง sheet ถามรหัส → sheet ปิด (`refresh`). label อยู่คอลัมน์ข้างช่อง
  (`LABEL_WIDTH` พอสำหรับ "App-Specific Password"), รหัสใน secure field กลายเป็น `Secret` เมื่อส่ง
- **ทางเข้า** — หน้า welcome (`accounts::welcome`) แทนทั้งหน้าต่างเมื่อเมลเปิดแล้วไม่มี account: ปุ่มต่อ `Offer`;
  ปุ่ม Add Account (ไอคอน `ADD_ACCOUNT`) ที่ footer ของ sidebar ข้าง Settings; Settings › Accounts มีการ์ด Add Account ใต้
  รายการ (`SettingsHost::add_account`); Reconnect… (ป้ายเดียวทุกจุด ไม่ว่าจะเปิด Password Required หรือ Sign In
  Required): กุญแจข้างชื่อ account ใน sidebar ของเมลและของปฏิทินกดได้เมื่อ account รอ sign in และมี `Reconnection`
  (`SidebarHost::reconnect`, `CalendarHost::reconnect`), Reconnect… ในหน้า account ของ Settings (`SettingsHost::reconnect`) และใน
  callout ของ reader (`ReaderHost::reconnect`); account ที่ sign in บนหน้าของ service ได้ Sign In Required จากทางเข้า
  เดียวกัน (`accounts::renew` ตาม `Reconnection::of`); sheet ทับ Settings และ Esc ปิดแค่ sheet
- **app (`app/signing_in`)** — `SignIns`: ทุก `Attempt` ได้ worker ของตัวเอง (`rune::task::spawn("ore-sign-in")`) ที่ sign in
  ผ่าน `Outside.sign_in: Arc<dyn SignIn>` (`Network` = `ore_sync::sign_in` กับ `Credentials::given`; `Nowhere` ใน demo,
  scene และ test ที่ไม่แตะ server ของใคร) แล้ว `Keychain::write` เมื่อ server รับ; ผลกลับทาง channel + `Wake` พร้อม ticket;
  `awaited` = ticket ที่ sheet รอ (Cancel ล้างมัน), `out` = ผลที่ยังไม่มา (`is_settled` รอจนครบ). `take_signed_in` ใน `poll`:
  - account ใหม่ที่ sheet รอ → `MailStore::add_account` (ไปลง disk ทาง `take_changes` ตามปกติ) แล้ว `Syncs::follow` เริ่ม
    worker ของมันใน poll ถัดไป; เพิ่มไม่ได้ → ลืมรหัสแล้วบอกบน sheet
  - account ใหม่ที่ถูก Cancel แต่ server รับไปแล้ว → `Keys::forget` (connection ที่ทำไปแล้วยกเลิกกลางทางไม่ได้)
  - รหัสใหม่ของ account ที่มีอยู่ → `account_signed_in` (`Event::SignedIn` ให้ทั้งเมลและปฏิทิน: ลองทันที
    ด้วยรหัสที่เพิ่งเก็บ เพราะ `Credentials` อ่าน keychain ทุก connection; worker ที่หยุดไปเริ่มใหม่) — แม้ Cancel ไปแล้ว รหัสที่ server รับคือรหัสที่ผู้ใช้ให้
  - ไม่ผ่าน → ประโยคจาก `why_not` (หรือเก็บรหัสไม่ได้) ไปที่ sheet เฉพาะเมื่อ sheet รอผลนั้น
- **app บนหน้าของ service (`app/signing_in/web`)** — `Outside.on_web: Arc<dyn OnWeb>`: `offers(service)` และ
  `sign_in(web, ready)` ที่ block บน worker — ส่ง `Page { address, stop }` ให้ `ready` ก่อนรอผู้ใช้; `Browser` ใช้
  `ore_oauth::SignIn` (`Purpose` ตาม `WebSignIn`: เพิ่มให้เลือก account, ต่ออายุเสนอ account ของมันเอง) กับ client ของ service ใน `Clients` (`ORE_GOOGLE_CLIENT_ID` + `ORE_GOOGLE_CLIENT_SECRET` ถ้า Google ให้,
  `ORE_MICROSOFT_CLIENT_ID`) ตอนเริ่ม หรือตอน build (ไม่มี → ไม่ offer service นั้น) แล้วถามว่าใคร sign in: Google ตาม ID
  token, Microsoft ตาม `graph::who` ที่ถามซ้ำเองหลัง 1, 2, 4 และ 8 s ขณะที่ยังตอบไม่ได้ชั่วคราว (`Unavailable`, `RateLimited`): ตอนนั้น
  ผู้ใช้ทำส่วนของตัวเองเสร็จแล้วและ code แลกได้ครั้งเดียว ถ้าเลิกตั้งแต่ครั้งแรกต้องผ่านทั้งหน้าใหม่; `Nowhere` (demo, scene) offer แต่ sign in แล้วบอกว่า run นี้ไม่ไปถึง service. worker ส่ง
  `Report::Page` แล้ว `Report::Signed`; หน้าของ ticket ที่ sheet รอ → `tx.open_url_then` แล้ว `accounts::page_opened`
  (callback เช็ก ticket อีกครั้ง), `Stop` เก็บไว้ให้ Cancel; หน้าของ sign in ที่ถูก Cancel แล้ว → หยุดทันที. การหยุดต่อไปยัง
  loopback บนเครื่อง จึงทำบน worker. renew: เช็ก `mismatch` ก่อนเขียน keychain (sign in เป็นคนอื่นไม่ทับของ account นี้);
  เพิ่ม: `already_in` บนหน้าต่าง → ลืม refresh token ที่เพิ่งเก็บแล้วบอกบน sheet — ไม่ revoke เพราะการ revoke ของ Google
  จบ grant ทั้งหมด รวมของ account ที่มีอยู่แล้ว
