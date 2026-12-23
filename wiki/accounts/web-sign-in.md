---
sources:
  - crates/ore-oauth/src
---

# Sign in ผ่านเว็บ (`ore-oauth`)

account ของ Google และ Microsoft sign in บนหน้าของ service เองใน browser ของผู้ใช้ตาม OAuth 2.0 สำหรับ native app
(RFC 8252): Ore ไม่เคยเห็นรหัสผ่าน, refresh token คือ secret ของ account ใน keychain (ดู [รหัสผ่าน](passwords.md))

- **`Client`** — endpoint ของ service (`authorize`, `token`, `revoke`), client id ของ Ore, scope; `secret` เฉพาะที่ service
  ขอ (desktop client ของ Google: ทุกสำเนาของ Ore มีมัน จึงไม่ใช่ความลับ — สิ่งที่พิสูจน์ว่า Ore ตัวที่ขอคือตัวที่แลกคือ PKCE);
  Microsoft (`ore_sync::graph::client`) เป็น public client: ไม่มี secret และไม่มี endpoint ให้ revoke, authority `common`
  (account ส่วนตัวและของที่ทำงาน), scope `openid offline_access User.Read Mail.ReadWrite Mail.Send`
  - app registration ใน Microsoft Entra ต้องตรงกับนี้: account ทุกชนิด, redirect URI `http://127.0.0.1` ใต้ Mobile and desktop
    applications (Microsoft ไม่ดู port ของ loopback), delegated permission ตาม scope ข้างบน
- **`Authorization`** — หน้า sign in: `client_id`, `redirect_uri`, `response_type=code`, scope, `code_challenge` (S256 ของ `Pkce`
  verifier 32 byte สุ่ม), `state` (32 byte สุ่ม), `login_hint` เมื่อรู้ address; `code(query)`: `error=access_denied` →
  `Declined`, error อื่น → `Refused(เหตุผล)`, state ไม่ตรง → `Mismatched`, ไม่มี code → `Refused`
- **`Loopback`** — `127.0.0.1:<port ที่ระบบเลือก>` ฟังเฉพาะขณะ sign in รอ (redirect `http://127.0.0.1:<port>`); request แรกที่
  `/?…` คือคำตอบ: ตอบหน้า "You’re signed in / Ore wasn’t signed in — close this tab" (ไม่แสดง code กลับ, `no-store`,
  `no-referrer`) แล้วคืน query; อย่างอื่น (favicon) 404; ตอบหลังอ่าน head ของ request ครบ (ไม่เกิน 256 KiB รวม cookie ที่ app
  อื่นตั้งไว้ให้ address นี้) แล้วปิดฝั่งเขียน — สิ่งที่ browser ส่งมาแต่ยังไม่ได้อ่านตอนปิดทำให้ connection ถูก reset และหน้าหาย;
  connection ที่ browser เปิดไว้ก่อนแต่ไม่ถามอะไรถูกปิดหลัง 1 s;
  `Stopper::stop` จาก thread อื่น (ปุ่ม Cancel) → `Stopped`
- **`exchange` / `refresh` / `revoke`** — form POST ไป token server (escape ทุกอย่างนอก unreserved ของ RFC 3986 ให้ `+ / =`
  ใน token รอด); `Tokens { access, lasts (expires_in หรือ 1 ชม.), refresh, identity, tenant }`; `Identity` (email, name) และ `tenant`
  (claim `tid`: directory ที่ Microsoft เก็บ account) อ่านจาก ID token ที่มาจาก token server ตรง ๆ บน TLS
  (OpenID Connect Core §3.1.3.7) ไม่ตรวจ signature และไม่ใช้ให้สิทธิ์อะไร;
  ปฏิเสธ → `ServerError`: `invalid_grant` / `interaction_required` / `consent_required` / `login_required` / 401 →
  `SignInRefused` (ต้อง sign in ใหม่; 401 เฉพาะเมื่ออ่านคำตอบออก), 429 → `RateLimited`, อื่น ๆ ทั้งหมด (`invalid_client`, 5xx, หน้าเว็บ
  ที่มาแทนคำตอบ, 200 ที่ไม่มี token, ไม่มีคำตอบ) → `Unavailable` — ไม่มีอันไหนบอกอะไรเรื่องสิ่งที่ request จะขอ จึงไม่เคยเป็น `Refused`; `revoke` ส่ง token ใน body (ไม่อยู่ใน address/log), 400 = จบไปแล้ว
- **`SignIn`** — หนึ่งการ sign in: `begin(client, hint)` เปิด `Loopback` และสร้าง `Authorization`, `page()` = หน้าที่ให้ browser
  เปิด, `stopper()`, `finish(http)` รอผู้ใช้กลับมา แลก code แล้วคืน `Granted { refresh, access, identity, tenant }`; ไม่มี refresh
  token → `NoRefreshToken`; คำตอบที่ถูกปฏิเสธหรือปลอม (state ไม่ตรง) ไม่แลกอะไร. `Granted::signed_in(identity)` =
  `SignedIn { email, name, tenant, refresh }` ตามคนที่ app ยืนยันว่า sign in (ไม่มี address → `Refused`): ID token ของ Google หรือ
  `/me` ของ Graph ด้วย access token ที่ได้ — `preferred_username` ใน ID token ของ Microsoft อาจไม่ใช่ address ของ mailbox
- **`AccessTokens`** — ถือ access token ไว้จนเหลือ 1 นาที แล้วแลกใหม่ด้วย refresh token ที่อ่านจาก `Keep` (keychain) ตอนนั้น;
  `Mutex`: ทุก thread ของ account (worker, การส่ง) รอการแลกครั้งเดียวกัน; `rejected(token)` (service ตอบ 401) → ไม่แจก
  อีก; การปฏิเสธ refresh token ตัวหนึ่งจำไว้แค่ 5 s (`REFUSAL_STANDS`) นับจากที่ service ตอบ: mail, ปฏิทิน, การดาวน์โหลดและ
  การส่งที่เจอ token หมดอายุพร้อมกันได้คำตอบจากการแลกครั้งเดียว. ไม่จำนานกว่านั้นเพราะบางการปฏิเสธหายเองโดยไม่มีตัวใหม่ใน
  keychain (account ถูกล็อกชั่วคราว, policy ขององค์กรที่ดูเครือข่ายหรืออุปกรณ์): การลองใหม่ตามเวลาที่บอกผู้ใช้ ("Ore tries again
  at …", เร็วสุด 15 นาที) จึงถาม service จริงทุกครั้ง และ Get Mail ก็เช่นกัน เว้นแต่กดภายใน 5 s นั้น; service ที่ให้ refresh token ใหม่ทุกครั้งที่แลก (Microsoft) → `Keep::replace(old, new)` (`RefreshToken` =
  `Keychain::replace`) แทนเฉพาะเมื่อที่เก็บอยู่ยังเป็นตัวที่แลก: ผู้ใช้ sign in ใหม่ระหว่างแลก → ของใหม่นั้นอยู่ต่อ, account ถูกลบ →
  ไม่เขียนคืน และทั้งสองกรณี access token ที่แลกมาใช้กับ request ที่รอมันเท่านั้น ไม่ถือไว้: request ถัดไปแลกตัวที่เก็บอยู่ตอนนั้น; นาฬิกา inject (`Clock`) — ทุกการอ่านเวลาผ่าน Rune
