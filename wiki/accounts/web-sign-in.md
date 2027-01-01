---
sources:
  - crates/ore-oauth/src
---

# Sign in ผ่านเว็บ (`ore-oauth`)

account ของ Google และ Microsoft sign in บนหน้าของ service เองใน browser ของผู้ใช้ตาม OAuth 2.0 สำหรับ native app
(RFC 8252): Ore ไม่เคยเห็นรหัสผ่าน, refresh token คือ secret ของ account ใน keychain (ดู [รหัสผ่าน](passwords.md)).
ที่ Microsoft ทุกคนเข้าผ่าน client เดียวของ Ore, ที่ Google แต่ละ account เข้าผ่าน client ที่ผู้ใช้ให้ ([client ที่ Google](google-clients.md))

- **`Client`** — ชื่อ service ที่ผู้ใช้รู้จัก (ใช้ในประโยคที่บอกผู้ใช้), endpoint (`authorize`, `token`), client id, scope; `secret` เฉพาะที่ service
  ขอ (desktop client ของ Google: เครื่องที่ใช้มันมีมัน จึงไม่พิสูจน์ว่าใครขอ — สิ่งที่พิสูจน์ว่า Ore ตัวที่ขอคือตัวที่แลกคือ PKCE);
  Microsoft (`ore_sync::graph::client`) เป็น public client: ไม่มี secret และไม่มี endpoint ให้ revoke, authority `common`
  (account ส่วนตัวและของที่ทำงาน), scope `openid offline_access User.Read Mail.ReadWrite Mail.Send`
  - app registration ใน Microsoft Entra ต้องตรงกับนี้: account ทุกชนิด, redirect URI `http://127.0.0.1` ของ public client, delegated permission ตาม scope ข้างบน.
    [Microsoft แนะนำ `127.0.0.1` มากกว่า `localhost` และไม่รับ `[::1]`](https://learn.microsoft.com/en-us/entra/identity-platform/reply-url)
    แต่ช่องกรอกในหน้า Azure ไม่รับ `http://127.0.0.1`: ใส่ใน [manifest](https://learn.microsoft.com/en-us/entra/identity-platform/reference-microsoft-graph-app-manifest)
    ที่ `publicClient.redirectUris` (`replyUrlsWithType` ชนิด `InstalledClient` ใน manifest แบบเก่า). เอกสารว่าไม่ดู port เฉพาะ `localhost` แต่ของจริงไม่ดูกับ `127.0.0.1` ด้วย
    (ถามด้วย client ของ app อื่นที่ลงไว้แบบนี้)
  - ขาด redirect นี้ ไม่มีใคร sign in ได้ และ Ore ไม่รู้: Microsoft บอกในหน้าของตัวเองแทนที่จะส่ง browser กลับมา Ore จึงรอจนผู้ใช้เลิก. ถามได้โดยไม่ต้องมี account: เปิด
    `https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?client_id=<id>&redirect_uri=http%3A%2F%2F127.0.0.1%3A49152&response_type=code&scope=openid`
    ลงไว้ถูก → หน้า sign in, ไม่ถูก → `The provided value for the input parameter 'redirect_uri' is not valid`. `/organizations` บอกเฉพาะเมื่อขอ `prompt=none`:
    ถูก → 302 กลับไปที่ redirect พร้อม `login_required`, ไม่ถูก → 200
  - `mail_scope` — scope ที่ account ขาดไม่ได้ ใน service ที่หน้า sign in ให้ผู้ใช้ติ๊กเลือกทีละอย่าง: `gmail.modify` ของ Google
    ([granular consent](https://developers.google.com/identity/protocols/oauth2/resources/granular-permissions)); Microsoft
    ให้ทั้งหมดหรือไม่ให้เลย จึงไม่มี
- **`Authorization`** — หน้า sign in: `client_id`, `redirect_uri`, `response_type=code`, scope, `code_challenge` (S256 ของ `Pkce`
  verifier 32 byte สุ่ม), `state` (32 byte สุ่ม) และสิ่งที่ `Purpose` ขอ: `Add` → `prompt=select_account` ให้ผู้ใช้เลือก account เสมอ (ถ้าไม่ขอ
  หน้าจะ sign in เป็น account ที่ browser เปิดค้างอยู่โดยไม่ถาม account ที่สองจึงเพิ่มไม่ได้เลย), `Renew(address)` → `login_hint` โดยไม่มี `prompt` จึงผ่านไป
  เลยถ้า browser ยัง sign in อยู่. ไม่ต้องขอ `prompt=consent` หรือ `access_type=offline` เพื่อให้ได้ refresh token: Google
  [ให้ app บน desktop ทุกครั้ง](https://developers.google.com/identity/protocols/oauth2/native-app), Microsoft ให้ตาม scope
  `offline_access`. `answer(query)` อ่าน query ที่ browser กลับมาด้วย: `state` ต้องเป็นของการ sign in นี้ (RFC 6749 §10.12) ไม่งั้น
  ไม่ใช่คำตอบของมันเลย — ยกเว้น `error` ที่ไม่มี `state` ซึ่ง[ตัวอย่างของ Microsoft](https://learn.microsoft.com/en-us/entra/identity-platform/v2-oauth2-auth-code-flow)
  เขียนแบบนั้น และที่ปลอมมาก็ไม่ให้ใครเข้า; `access_denied` → `Declined`, error อื่น → `Refused(ประโยคของ Ore ตามชนิด)`,
  ไม่มี code → `Refused`
- **`Loopback`** — `127.0.0.1:<port ที่ระบบเลือก>` ฟังเฉพาะขณะ sign in รอ (redirect `http://127.0.0.1:<port>`). โปรแกรมไหนบน
  เครื่องและหน้าไหนใน browser ก็ถามที่นี่ได้ จึงจบการรอเฉพาะ `/?…` ที่ `Authorization::answer` บอกว่าเป็นคำตอบของการ sign in นี้: tab
  เก่าของการ sign in ก่อนหน้า หรือคำตอบที่แต่งขึ้น ได้ 400 พร้อมหน้าที่บอกว่าไม่ใช่การ sign in ที่ Ore รอ แล้วรอต่อ; อย่างอื่น (favicon) 404.
  หน้าที่ตอบเมื่อได้ code คือ "Go back to Ore" ไม่ใช่ "signed in": ตอนนั้นยังไม่ได้แลก code ผลจริง Ore เป็นคนบอก
  (ไม่แสดง code กลับ, `no-store`, `no-referrer`); ตอบหลังอ่าน head ของ request ครบ (ไม่เกิน 256 KiB รวม cookie ที่ app
  อื่นตั้งไว้ให้ address นี้) แล้วปิดฝั่งเขียน — สิ่งที่ browser ส่งมาแต่ยังไม่ได้อ่านตอนปิดทำให้ connection ถูก reset และหน้าหาย;
  connection ที่ browser เปิดไว้ก่อนแต่ไม่ถามอะไรถูกปิดหลัง 1 s, ที่หายไปก่อนรับไม่จบการรอ;
  `Stopper::stop` จาก thread อื่น (ปุ่ม Cancel) → `Stopped`
- **`exchange` / `refresh` / `revoke`** — form POST ไป token server (escape ทุกอย่างนอก unreserved ของ RFC 3986 ให้ `+ / =`
  ใน token รอด); `refresh` บอก scope เดิมทั้งหมดเฉพาะที่ผู้ใช้ให้ทั้งหมดหรือไม่ให้เลย (`mail_scope` ไม่มี: Microsoft ซึ่ง[ไม่บอกแล้วเคยถูกอ่านเป็นขอ token ของอย่างอื่น](https://learn.microsoft.com/en-us/answers/questions/192699/confusing-error-message-on-failed-refresh-token-re));
  Google ให้เลือกทีละอย่าง ขอเกินที่ให้ไว้จะถูกปฏิเสธ; `Tokens { access, lasts (expires_in หรือ 1 ชม.), refresh, scopes, identity, tenant }` (`scopes` ไม่มี = ได้ทุกอย่างที่ขอ,
  RFC 6749 §5.1); `Identity` (email, name) และ `tenant`
  (directory ที่ Microsoft เก็บ account: claim `tid` ซึ่ง[เอกสารหนึ่ง](https://learn.microsoft.com/en-us/entra/identity-platform/access-token-claims-reference)ว่าต้องขอ
  scope `profile` ที่ Ore ไม่ได้ขอ, ไม่มีก็อ่านจาก `iss` ซึ่งมีเสมอ) อ่านจาก ID token ที่มาจาก token server ตรง ๆ บน TLS
  (OpenID Connect Core §3.1.3.7) ไม่ตรวจ signature และไม่ใช้ให้สิทธิ์อะไร;
  429 → `RateLimited`; ปฏิเสธด้วย `error` ของ OAuth → ตามชนิดของ `Refusal`; 401 ที่อ่านออกแต่ไม่มี `error` → `SignInRefused`;
  ที่เหลือ (5xx, หน้าเว็บที่มาแทนคำตอบ, 200 ที่ไม่มี token, ไม่มีคำตอบ) → `Unavailable` ไม่เคยบอกให้ sign in ใหม่ เพราะอาจไม่ใช่ service ที่ตอบ.
  ไม่มีอันไหนบอกอะไรเรื่องสิ่งที่ request จะขอ จึงไม่เคยเป็น `Refused`; `revoke` ส่ง token ใน body (ไม่อยู่ใน address/log), 400 = จบไปแล้ว
- **`Refusal`** — ชนิดของการปฏิเสธ จาก `error` ของ OAuth และ `suberror` ที่ Microsoft ให้มาด้วย ทั้งที่ token server และที่หน้า sign in;
  ผู้ใช้อ่านประโยคของ Ore ตามชนิดเสมอ ไม่ใช่ `error_description` ซึ่งเขียนให้คนทำ app (เลข AADSTS, trace id, หลายบรรทัด) และ
  [Microsoft บอกว่าอย่าให้ app อิงมัน](https://learn.microsoft.com/en-us/entra/identity-platform/reference-error-codes).
  ประโยคบอกแค่ว่าเกิดอะไร เพราะที่ที่มันแสดงต่อท้ายว่าต้องทำอะไร (Reconnect…, Ore tries again at …)

  | ชนิด | `error` (`suberror`) | account |
  |---|---|---|
  | `Ended` | `invalid_grant` | `SignInRefused` |
  | `StepWanted` | `interaction_required`, `login_required`, `invalid_grant` (`basic_action`, `additional_action`, `message_only`, `user_password_expired`) | `SignInRefused` |
  | `ConsentMissing` | `consent_required` หรือ `suberror` เดียวกัน | `SignInRefused` |
  | `ShutOut` | `unauthorized_client`, `access_denied` ตอน refresh, `admin_policy_enforced` (Google) | `Unavailable`: ผู้ใช้ sign in ใหม่ไม่ช่วย ผู้ดูแลต้องอนุญาต Ore ก่อน และ Ore ลองเองต่อไป |
  | `Busy` | `temporarily_unavailable`, `server_error`, 5xx ที่มี `error` ที่ไม่รู้จัก | `Unavailable` |
  | `ClientGone` | `invalid_client`, `deleted_client`: client ถูกลบหรือเปลี่ยน secret | `SignInRefused`: ผู้ใช้ sign in ผ่าน client อื่นได้ |
  | `Misasked` | ที่เหลือ (`invalid_scope` …): ผิดที่ Ore ไม่ใช่ที่ account | `Unavailable` |
- **`SignIn`** — หนึ่งการ sign in: `begin(client, purpose)` เปิด `Loopback` และสร้าง `Authorization`, `page()` = หน้าที่ให้ browser
  เปิด, `stopper()`, `finish(http)` รอผู้ใช้กลับมา แลก code แล้วคืน `Granted { refresh, access, identity, tenant }`; ไม่มี refresh
  token → `NoRefreshToken`; ผู้ใช้ไม่ได้ให้ `mail_scope` → `NoMail` ก่อนเขียนอะไรลง keychain: ถ้าเก็บไว้ account ใหม่จะไม่มีเมล และ
  การ sign in ใหม่จะแทน token ที่ยังใช้ได้ด้วยตัวที่ใช้ไม่ได้ (ปฏิทินที่ไม่ได้ติ๊กไม่ห้ามการ sign in: ปฏิทินรอเอง). `Granted::signed_in(identity)` =
  `SignedIn { email, name, tenant, refresh }` ตามคนที่ app ยืนยันว่า sign in (ไม่มี address → `Refused`): ID token ของ Google หรือ
  `/me` ของ Graph ด้วย access token ที่ได้ — `preferred_username` ใน ID token ของ Microsoft อาจไม่ใช่ address ของ mailbox
- **`AccessTokens`** — ถือ access token ไว้จนเหลือ 1 นาที แล้วแลกใหม่ด้วย `Grant` (refresh token และ client ที่ได้มันมา ซึ่งเป็นตัวเดียวที่แลกได้) ที่อ่านจาก `Keep` (keychain) ตอนนั้น;
  `Mutex`: ทุก thread ของ account (worker, การส่ง) รอการแลกครั้งเดียวกัน; `rejected(token)` (service ตอบ 401) → ไม่แจก
  อีก; การปฏิเสธ refresh token ตัวหนึ่งจำไว้แค่ 5 s (`REFUSAL_STANDS`) นับจากที่ service ตอบ: mail, ปฏิทิน, การดาวน์โหลดและ
  การส่งที่เจอ token หมดอายุพร้อมกันได้คำตอบจากการแลกครั้งเดียว. ไม่จำนานกว่านั้นเพราะบางการปฏิเสธหายเองโดยไม่มีตัวใหม่ใน
  keychain (account ถูกล็อกชั่วคราว, policy ขององค์กรที่ดูเครือข่ายหรืออุปกรณ์): การลองใหม่ตามเวลาที่บอกผู้ใช้ ("Ore tries again
  at …", เร็วสุด 15 นาที) จึงถาม service จริงทุกครั้ง และ Get Mail ก็เช่นกัน เว้นแต่กดภายใน 5 s นั้น; service ที่ให้ refresh token ใหม่ทุกครั้งที่แลก (Microsoft) → `Keep::replace(old, new)` (ลงท้ายที่
  `Keychain::replace`) แทนเฉพาะเมื่อที่เก็บอยู่ยังเป็นตัวที่แลก: ผู้ใช้ sign in ใหม่ระหว่างแลก → ของใหม่นั้นอยู่ต่อ, account ถูกลบ →
  ไม่เขียนคืน และทั้งสองกรณี access token ที่แลกมาใช้กับ request ที่รอมันเท่านั้น ไม่ถือไว้: request ถัดไปแลกตัวที่เก็บอยู่ตอนนั้น; นาฬิกา inject (`Clock`) — ทุกการอ่านเวลาผ่าน Rune
