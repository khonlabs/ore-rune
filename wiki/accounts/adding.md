---
sources:
  - crates/ore-core/src/adding.rs
  - crates/ore-sync/src/sign_in.rs
  - features/accounts/src
  - apps/desktop/src/app/signing_in.rs
---

# เพิ่ม account และ sign in ใหม่ (`ore_core::adding`, `ore_sync::sign_in`, `features/accounts`, `app/signing_in`)

เกี่ยวข้อง: [Accounts](accounts.md), [Sign in ผ่านเว็บ](web-sign-in.md), [client ที่ Google](google-clients.md), [ผู้ให้บริการที่ Ore รู้จัก](providers.md), [รหัสผ่าน](passwords.md)

ไม่มีอะไรถูกเก็บจนกว่าการ sign in จะถูกรับ: sign in ก่อน แล้วจึงเก็บรหัส (หรือ refresh token) และเพิ่ม account

- **domain (`adding`)** — `read(&Entered, &MailStore) -> Result<Trial, Problem>`: iCloud Mail (`Kind::Icloud`, ชื่อและ
  ที่อยู่ `@icloud.com`/`@me.com`/`@mac.com` + app-specific password), Gmail (`Kind::Gmail`: ที่อยู่ใดก็ได้รวม Workspace + app
  password ที่ตัดช่องว่างออก, `Servers::gmail` = imap.gmail.com 993 / smtp.gmail.com 465 TLS ด้วยที่อยู่เต็ม, account ใหม่เป็น
  `Provider::GmailImap` + `Organization::Labels`), ผู้ให้บริการที่ Ore รู้ server อยู่แล้ว (`Kind::Preset`, [หน้าของมัน](providers.md)) หรือ Other Mail Server (`Kind::Imap`: host, port,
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
  (sign in เป็น account อื่น → ประโยคบอกให้ใช้ account ของมันเอง). หน้าของ service ให้ Ore เข้าในฐานะ client หนึ่ง: `Via::Microsoft | OwnGoogle | FounderGoogle`
  บอกว่าของใคร, `Access` = `Via` พร้อมสิ่งที่ผู้ใช้ให้ (ไฟล์ของ client, Invite Code); `WebSignIn::Add(Access) | Renew(Renewal, Option<Access>)`: ต่ออายุโดยไม่ให้อะไร =
  ผ่าน client เดิมของ account. `Offer::Password(Kind) | Web(Via)`, `Offer::LEADING` = Gmail, iCloud Mail, Outlook, `Offer::presets` = ผู้ให้บริการที่ Ore รู้ server, `Offer::OTHER` = server อื่น; `Offer::ways` = ทางที่ให้เลือกเคียงกันสำหรับเมลเดียวกัน
  (Gmail: App Password, Google Sign‑In) เริ่มที่ App Password เพราะไม่ต้องเตรียมอะไรนอกจาก account; `Offer::turns_to` = ทางที่ไปต่อได้โดยสิ่งที่พิมพ์ไว้ยังอยู่ รวม client ของ founder ที่ไม่อยู่ใน `ways` เพราะไปจากลิงก์ใต้ Google Sign‑In เท่านั้น. `Failure { why, remedy }` = ประโยคที่บอก และหน้าที่ไปแก้เมื่อมี
- **sign in (`ore_sync::sign_in`)** — IMAP ก่อนแล้ว SMTP, แต่ละ server ลองทีละ username: ถูกปฏิเสธ → username ถัดไป,
  อย่างอื่น (ไปไม่ถึง, คำตอบที่ไม่เข้าใจ) → จบเลยเพราะ username อื่นไม่ช่วย; connection ที่ sign in แล้ว LOGOUT/QUIT อย่างสุภาพ
  — worker ของ account ต่อเอง
- **sheet (`features/accounts`)** — `Sheet { Closed | Choosing | Open(Box<Form>) }`; `Form` ถือ `purpose` (`Add(Offer)` |
  `Renew { account, trial }` | `SignInAgain { renewal, through }`), ช่องที่กรอก, `client` (`ClientFile`) และ `phase` (`Entering(Option<Said>)` | `SigningIn` |
  `InBrowser(Browser)`, `Browser` = `Opening` | `Opened(page)` | `Unopened { page, why }`); `step(&mut Sheet, Event) -> Effect`
  - **เลือกผู้ให้บริการก่อน แล้วจึงกรอก** (`picker.rs`) — Gmail, iCloud Mail และ Outlook เป็น tile, ที่เหลือที่ Ore รู้จักเป็นสองคอลัมน์ข้างใต้, Other Mail Server แถวสุดท้าย:
    แต่ละ form จึงถามเฉพาะสิ่งที่ผู้ให้บริการนั้นต้องการ. Back กลับมาที่นี่ (ไม่มีระหว่างรอ sign in) และทิ้งสิ่งที่พิมพ์ไว้ เพราะ address ของผู้ให้บริการอื่นเป็นคนละอัน.
    ทางที่ host sign in ไม่ได้ (`AccountsHost::signs_in_via`) ไม่แสดงทั้งใน sheet และ welcome
  - **Google Sign‑In** — สองขั้น: สร้าง client ใน Google Cloud แล้วเลือกไฟล์ JSON ของมันใน dialog ของระบบ, Ore อ่านบน worker (`Effect::ReadClient` → `ClientRead`): `ClientFile` = `None` | `Reading(path)` | `Read(client)` |
    `Unread(why)`; คำตอบของไฟล์ที่ไม่ใช่ตัวที่เลือกล่าสุดถูกทิ้ง. แสดงชื่อ project และ client id ให้รู้ว่าเป็นตัวไหน ไม่แสดง secret
  - **Have an invite code?** — ลิงก์ขีดเส้นใต้สีจางใต้สองขั้นนั้น ไม่ใช่ทางที่สามเคียงกัน เพราะมีคนใช้ไม่กี่คน (client ของ founder): ช่อง Invite Code มาหลังกดเท่านั้น. code ผิดรู้เมื่อเปิดผนึกบน worker ไม่ใช่ใน sheet
  - **Edit Servers** — ผู้ให้บริการที่ Ore รู้จักบอก server ที่จะใช้ไว้ใต้ช่อง; ลิงก์นี้เปลี่ยนเป็น form ของ Other Mail Server ที่กรอก server เหล่านั้นและสิ่งที่พิมพ์ไว้ให้แล้ว (`Event::EditServers`)
  - **Reconnect Account** — ชื่อเดียวทั้งที่ถามรหัสใหม่และที่ sign in บนหน้าของ service. account Google ถามก่อนว่า client เดิมยังเก็บไว้ไหม (`Again::Looking`, `Effect::FindClient` → `ClientKept`): เก็บไว้ → ไม่ต้องให้อะไร
    มีแค่ปุ่ม Continue with Google และลิงก์ไปใช้ client อื่น, ไม่ → ให้ client ใหม่ตั้งแต่แรก. Outlook มี client เดียวจึงไม่มีลิงก์
  - **ระหว่างอยู่บนหน้าของ service** — browser เปิดหน้าแล้ว → การ์ดบอกว่ารอ พร้อมลิงก์ Open Again, เปิดไม่ได้ → callout บอกเหตุผล + ลิงก์ให้เปิดเอง; ตัวเลือกอื่นถูกปิดระหว่างรอ
  - **หน้าตา** (`sheet.rs`, `sheet/`) — คอลัมน์เดียว: หัวบอกว่าเป็นเมลของใคร (mark + ชื่อ หรือ address ของ account ที่ต่ออายุ), label อยู่เหนือช่องเพราะชื่ออย่าง "App-Specific Password" ยาวกว่าคอลัมน์ข้างที่สมดุล,
    ลิงก์ที่พาไปสร้างรหัสอยู่ท้าย label และสิ่งที่ต้องรู้ก่อนอยู่ใต้ช่อง; body เลื่อนได้ (`body_scrollable`) ปุ่มอยู่กับที่
    เพราะ form ของ server อื่นสูงกว่าหน้าต่างเล็กสุด. สิ่งที่คนส่วนใหญ่ไม่ใช้เป็นลิงก์สีจาง (`aside`) ไม่แย่งสายตาจากปุ่มหลัก
  - Sign In, Reconnect, Continue with … หรือ Return อ่าน form (`Form::read` ผ่าน `adding::read`) ก่อน step: ไม่ผ่าน →
    `Said::Field(problem)` ใต้ช่องนั้น, ผ่าน → รอ (Cancel = เลิกรอ); ไม่สำเร็จ → `Said::Servers(failure)` เหนือปุ่ม พร้อมลิงก์ไปหน้าที่แก้ได้เมื่อมี;
    แก้ช่องใดก็ล้างสิ่งที่บอกไว้; account ที่ถูกลบระหว่าง sheet ถามรหัส → sheet ปิด (`refresh`). รหัสใน secure field กลายเป็น `Secret` เมื่อส่ง
- **ทางเข้า** — หน้า welcome (`accounts::welcome`) แทนทั้งหน้าต่างเมื่อเมลเปิดแล้วไม่มี account: Gmail, iCloud Mail และ Outlook ไปที่ form ของมันเลย, Another Provider เปิดหน้าเลือก;
  ปุ่ม Add Account (ไอคอน `ADD_ACCOUNT`) ที่ footer ของ sidebar ข้าง Settings และ Add… ใน Settings › Accounts (`SettingsHost::add_account`) เปิดหน้าเลือก (`accounts::choose`); Reconnect… (ป้ายเดียวทุกจุด):
  กุญแจข้างชื่อ account ใน sidebar ของเมลและของปฏิทินกดได้เมื่อ account รอ sign in และมี `Reconnection`
  (`SidebarHost::reconnect`, `CalendarHost::reconnect`), Reconnect… ในหน้า account ของ Settings (`SettingsHost::reconnect`) และใน
  callout ของ reader (`ReaderHost::reconnect`), ทั้งหมดผ่าน `accounts::renew` ตาม `Reconnection::of`; sheet ทับ Settings และ Esc ปิดแค่ sheet
- **app (`app/signing_in`)** — `SignIns`: ทุก `Attempt` ได้ worker ของตัวเอง (`rune::task::spawn("ore-sign-in")`) ที่ sign in
  ผ่าน `Outside.sign_in: Arc<dyn SignIn>` (`Network` = `ore_sync::sign_in` กับ `Credentials::given`; `Nowhere` ใน demo,
  scene และ test ที่ไม่แตะ server ของใคร) แล้ว `Keychain::write` เมื่อ server รับ; ผลกลับทาง channel + `Wake` พร้อม ticket;
  `awaited` = ticket ที่ sheet รอ (Cancel ล้างมัน), `out` = ผลที่ยังไม่มา (`is_idle` รอจนครบ). `take_signed_in` ใน `poll`:
  - account ใหม่ที่ sheet รอ → `MailStore::add_account` (ไปลง disk ทาง `take_changes` ตามปกติ) แล้ว `Syncs::follow` เริ่ม
    worker ของมันใน poll ถัดไป; เพิ่มไม่ได้ → ลืมรหัสแล้วบอกบน sheet
  - account ใหม่ที่ถูก Cancel แต่ server รับไปแล้ว → `Keys::forget` (connection ที่ทำไปแล้วยกเลิกกลางทางไม่ได้)
  - รหัสใหม่ของ account ที่มีอยู่ → `account_signed_in` (`Event::SignedIn` ให้ทั้งเมลและปฏิทิน: ลองทันที
    ด้วยรหัสที่เพิ่งเก็บ เพราะ `Credentials` อ่าน keychain ทุก connection; worker ที่หยุดไปเริ่มใหม่) — แม้ Cancel ไปแล้ว รหัสที่ server รับคือรหัสที่ผู้ใช้ให้
  - ไม่ผ่าน → ประโยคจาก `why_not` (หรือเก็บรหัสไม่ได้) ไปที่ sheet เฉพาะเมื่อ sheet รอผลนั้น
- **app บนหน้าของ service (`app/signing_in/web`)** — `Outside.on_web: Arc<dyn OnWeb>`: `offers(via)` และ
  `sign_in(web, ready)` ที่ block บน worker — ส่ง `Page { address, stop }` ให้ `ready` ก่อนรอผู้ใช้; `Browser` หา client ที่จะเข้าก่อน (`Through`: ของ Ore ที่ Microsoft, ที่ผู้ใช้ให้,
  ที่ Invite Code เปิดได้ หรือที่เก็บไว้กับ account) แล้วใช้ `ore_oauth::SignIn` (`Purpose` ตาม `WebSignIn`: เพิ่มให้เลือก account, ต่ออายุเสนอ account ของมันเอง). ของ Ore ที่ Microsoft คือ
  `ORE_MICROSOFT_CLIENT_ID` ตอนเริ่ม หรือตอน build (ไม่มี → ไม่ offer). จากนั้นถามว่าใคร sign in: Google ตาม ID
  token แล้วถาม Gmail ว่าให้ client นี้เข้าไหมก่อนเก็บอะไร ([client ที่ Google](google-clients.md)), Microsoft ตาม `graph::who` ที่ถามซ้ำเองหลัง 1, 2, 4 และ 8 s ขณะที่ยังตอบไม่ได้ชั่วคราว (`Unavailable`, `RateLimited`): ตอนนั้น
  ผู้ใช้ทำส่วนของตัวเองเสร็จแล้วและ code แลกได้ครั้งเดียว ถ้าเลิกตั้งแต่ครั้งแรกต้องผ่านทั้งหน้าใหม่; `Nowhere` (demo, scene) offer แต่ sign in แล้วบอกว่า run นี้ไม่ไปถึง service. worker ส่ง
  `Report::Page` แล้ว `Report::Signed`; หน้าของ ticket ที่ sheet รอ → `tx.open_url_then` แล้ว `accounts::page_opened`
  (callback เช็ก ticket อีกครั้ง), `Stop` เก็บไว้ให้ Cancel; หน้าของ sign in ที่ถูก Cancel แล้ว → หยุดทันที. การหยุดต่อไปยัง
  loopback บนเครื่อง จึงทำบน worker. renew: เช็ก `mismatch` ก่อนเขียน keychain (sign in เป็นคนอื่นไม่ทับของ account นี้);
  เพิ่ม: `already_in` บนหน้าต่าง → ลืม refresh token ที่เพิ่งเก็บแล้วบอกบน sheet — ไม่ revoke เพราะการ revoke ของ Google
  จบ grant ทั้งหมด รวมของ account ที่มีอยู่แล้ว
