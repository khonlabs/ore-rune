---
sources:
  - crates/ore-ai/src
  - apps/desktop/src/app/assistant.rs
  - features/reader/src/summary.rs
  - features/reader/src/translation.rs
  - features/composer/src/assist.rs
  - features/settings/src/ai.rs
---

# ผู้ช่วย AI (`ore-ai`, `reader/summary`, `reader/translation`, `composer/assist`, `features/assistant`, `settings/ai`, `settings/ai/style`, `app/assistant`)

เกี่ยวข้อง: [แชตกับผู้ช่วย](assistant-chat.md), [รหัสผ่าน](../accounts/passwords.md)

ผู้ใช้เอา key ของตัวเองมา (BYOK): OpenAI, Google Gemini, Anthropic Claude หรือ server ใดก็ได้ที่พูด Chat Completions ของ
OpenAI (Ollama, LM Studio, vLLM, OpenRouter …). Ore ไม่มี server กลาง ไม่ส่งอะไรจนผู้ใช้เลือก provider และไม่ส่งอะไรนอกจาก
สิ่งที่ผู้ใช้ขอ ตอนที่ขอ

- **ตั้งค่า (`Setup`, `settings/ai`)** — provider (`None` = Off), model ต่อ provider, address ของ server ที่พูด API ของ OpenAI
  (`Endpoint::parse`: `https:` หรือ `http:` ไปเครื่องนี้เท่านั้น), และว่ามี key อยู่ใน keychain ไหม (flag เท่านั้น ไม่ใช่ key).
  เปลี่ยนเป็น `Change` → `Setup::apply` + `Preference::Ai` (prefs: `ai.provider`, `ai.endpoint`, `ai.<provider>.model`,
  `ai.<provider>.key`). `offer()`: `Off` (ไม่มีปุ่ม AI ที่ไหน), `Unready` (ปุ่มพาไป Settings › AI), `Ready` (ถามได้)
- **ภาษา (`Language`, `Setup::language`, `App::reads_in`)** — แถว Language ใน Settings › AI (`settings-ai-language`, prefs
  `ai.language`): Automatic (`None`) หรือหนึ่งใน `Language::ALL` (`Language::title`: ชื่อที่เจ้าของภาษาเรียก · ชื่ออังกฤษ).
  ภาษาที่ผู้ใช้อ่าน = `App::reads_in()`: ที่เลือกไว้ → ภาษาของเครื่อง (`Outside::system_language` จาก
  `rune::system_languages()` ผ่าน `Language::of_locale`) → English; ใช้เป็นปลายทางของการแปลและชื่อ starter ของแชต
  (`ReaderHost::reads_in`, `AssistantHost::reads_in`). สรุปและคำตอบยังตามภาษาของเมลเมื่อเป็น Automatic. `Language::of(text)`
  เดาภาษาของข้อความ: ตัวอักษรเฉพาะภาษา (`Script`) ก่อน, ภาษาที่ใช้อักษรละตินร่วมกันดูจากคำสั้นที่ใช้บ่อย (ต้องเจออย่างน้อย 3
  และมากกว่าภาษารองเท่าตัว ไม่งั้นไม่เดา)
- **key** — พิมพ์ใน secure field → `SettingsHost::keep_key` → worker `ore-ai` เก็บใน `Vault` (`SystemKeychain` service
  `com.khonlabs.ore.ai`, ชื่อ = `Provider::name`), flag ตั้งหลัง keychain ยืนยันเท่านั้น; อ่านจาก keychain ทุกครั้งที่ job ถาม
  (ไม่ถือไว้ใน memory); keychain บอกว่าไม่มี → `Failure::NoKey` แล้ว flag ถูกล้างให้ Settings ขอใหม่. Remove Key ลืมบน worker
  เดียวกัน
- **request (`wire`)** — `ask(ready, key, prompt) -> Call` / `answer(provider, status, body)`; dialect ต่อ provider: Chat
  Completions (`Authorization: Bearer`), Gemini `generateContent` (`x-goog-api-key`), Claude Messages (`x-api-key` +
  `anthropic-version`); `list_models` / `models` (เฉพาะ model ที่เขียน และที่ API ที่ Ore ใช้รับ:
  OpenAI แสดง[รุ่น pro](https://developers.openai.com/api/docs/models/gpt-5.5-pro.md) และรุ่นที่คุยสดด้วย ทั้งที่ Chat Completions ไม่รับ;
  ใหม่สุดก่อนเมื่อ provider บอก). app แปลง `Call` เป็น `ore_net::Request` ผ่าน `Http` เดียวกับ API อื่น (5 นาที, คำตอบไม่เกิน 96 MiB); `FetchError` / status → `Failure`
  (`NotSetUp`, `NoKey`, `Keychain`, `KeyRefused`, `NoModel`, `Limited`, `TooLong`, `Busy`, `Declined`, `Empty`, `CutShort`,
  `Refused`, `Unreachable`, `Unanswered`, `Garbled`) เป็นประโยคที่บอกผู้ใช้ได้เลย; `needs_setup()` → ปุ่ม Open Settings.
  `CutShort(text)` = model หยุดเพราะชนเพดานความยาว (`finish_reason: length`, `max_tokens`, `MAX_TOKENS`): สรุป แปล แชต และ style
  ใช้เท่าที่ได้ (`as_far_as_it_goes`) แต่การเขียนแทนข้อความของผู้ใช้ไม่ใช้ เพราะท้ายข้อความของเขาจะหายไปเงียบ ๆ
- **prompt (`Task` → `Prompt`)** — `Summarize { conversation }` (transcript Markdown ของทั้ง conversation), `Write { instructions,
  context }`, `Rewrite { text, how, context }` (`Rewrite::ALL`: Improve, Proofread, Shorten, Formal, Friendly; และ
  `Translate(Language)`), `Translate { text, to }` (ข้อความของเมลหนึ่งฉบับ เป็นภาษาที่ผู้ใช้อ่าน); `Context` = ผู้เขียน,
  ผู้รับ, subject, draft, เมลที่ quote, และว่า draft มี signature อยู่แล้วไหม (มี → model ไม่ลงชื่อ). สิ่งที่มาจากเมลอยู่ใน fence
  (`<conversation>`, `<draft>`, `<text>`) และ `GROUND_RULES` บอกว่าเป็นข้อมูล ไม่ใช่คำสั่ง; เขียนในภาษาของข้อความหรือของคำสั่ง;
  เมลถูกตัดที่ `MOST_READ` (48,000 ตัวอักษร); Write ไม่มีบรรทัด subject ไม่มีช่องให้เติม ไม่แต่งสิ่งที่ไม่รู้. คำตอบผ่าน `tidy`
  (ตัด code block, quote หรือ tag ที่ห่อ, บรรทัด subject, ความคิดที่ model บนเครื่องเขียนก่อนตอบ) แล้ว `Text::parse` เป็น `Block`
  (ย่อหน้า, หัวข้อ, รายการ) ที่ feature วาดเอง ไม่ render Markdown ของ model
- **สรุป (`reader/summary`)** — state machine `Summary`: Idle → Gathering { open, of } (body ที่มันอ่านต้องมาก่อน เหมือน Copy as
  Markdown) → Asking { ask, of } → Shown { of, text } | Failed { of, why }; `of` = `Summed::Conversation` (ทั้ง conversation) หรือ
  `Summed::Message(id)` (ฉบับเดียว) — มีสรุปได้ทีละอัน ขออันใหม่แทนอันเดิม. ทั้ง conversation: ปุ่ม ✦ บน toolbar
  (`reader-summarize`, พับเข้า More เมื่อแคบ) และ Message › Summarize Conversation → การ์ด `reader-summary` เหนือ conversation. ฉบับเดียว: Summarize Message ใน More
  ของการ์ดหรือเมนูของ bubble (`reader-menu-summarize`, ใต้วิธีตอบ) และปุ่ม ✦ บน bubble ที่เปิดอยู่
  (`reader-message-{id}-summarize`, กดซ้ำ = ปิด/หยุด) — เฉพาะ conversation ที่มีมากกว่าหนึ่งฉบับ (ฉบับเดียวทั้ง conversation
  ใช้ปุ่มของ toolbar) → การ์ด
  เดียวกันชื่อ "Summary of This Message" เหนือเนื้อหาของฉบับนั้น (`summary::of_message`); อ่าน body ของฉบับนั้นฉบับเดียว
  (`transcript::written_of`). การ์ดมี Copy, Close, Try Again (ถามสิ่งเดิม), Open Settings; เปิดเมลอื่น = ทิ้ง (คำตอบที่มาทีหลังไม่ตรง
  `AskId` → ไม่สนใจ)
- **แปล (`reader/translation`)** — state machine `Translation` ต่อข้อความ: None → Gathering(Language) (รอ body) →
  Asking { ask, to } → Translated(Said) ⇄ Original(Said) | Failed { why, to }; `Translations` เก็บต่อ `MessageId` (ใหม่สุด 200,
  ที่กำลังมาไม่ถูกทิ้ง), อยู่ตลอด run: กลับมาเปิดเมลเดิมไม่ถามซ้ำ, ออกจาก conversation ทิ้งเฉพาะที่ยัง Gathering. สิ่งที่ส่ง =
  `plain(fresh(document))` ของฉบับนั้น (ไม่รวมประวัติที่ quote) ใน `<text>` กับ `Task::Translate { text, to }`; คำตอบอ่านด้วย
  `Text::parse_mail` (คงการขึ้นบรรทัดของเมล, cell ของตารางคั่นด้วย ` · `, เฉพาะบรรทัดที่ mark ไว้เท่านั้นที่เป็นหัวข้อ) แล้ววาดแทน
  body ในที่เดิม (`reader-translated-{id}`) ใต้แถบ `reader-translation-{id}` ("Translated to English · Show Original" /
  "Translating… · Stop" / เหตุที่ล้ม + Try Again, Open Settings, Dismiss); การ์ดที่ยุบอยู่แสดงต้นคำแปลแทน preview; ไฟล์แนบยังอยู่.
  สามระดับ: ปุ่มลูกโลกบน bubble (`reader-message-{id}-translate`, ถามเสมอ), More ของการ์ดและเมนูของ bubble
  (`reader-menu-translate`), และทั้ง conversation (`reader-translate` บน toolbar, Message › Translate Conversation = `Act::Translate`): แปลเฉพาะฉบับของ
  คนอื่นที่ preview ไม่ได้อยู่ในภาษาที่ผู้ใช้อ่านชัด ๆ (`foreign`, memo ด้วย `Selector` ตาม revision), ครบแล้วปุ่มเดิมกลายเป็น
  Show Original; ไม่มีอะไรต้องแปล → ไม่มีปุ่ม. `reader::shown` รวมฉบับที่ยัง Gathering ให้ app อ่าน body; `reader::poll_translations`
  (ใน `App::poll`) ถามเมื่อ body มา; `ReaderHost::translate` → `Purpose::Translation` → `reader::translated`. แต่ละฉบับเป็น
  request ของตัวเอง (worker ถามได้ 3 อันพร้อมกัน)
- **เขียน (`composer/assist`)** — แถบ `<id>-assist-bar` เหนือปุ่ม Send, เปิด/ปิดด้วยปุ่ม ✦ หรือ ⌘J (Message › Write with AI…):
  state machine `Phase`: Closed → Open → Working(Job) → (ใส่ข้อความ) Open | Failed(Problem). Write: คำสั่งของผู้ใช้ (ว่าง = ตอบเมลที่
  quote) → ข้อความแทนส่วนที่เลือก หรือส่วนที่ผู้ใช้เขียนเอง (`Draft::own_range`: ไม่รวม quote และ signature) หรือที่ caret;
  Rewrite › ห้าแบบกับส่วนที่เลือกหรือส่วนของผู้ใช้ (+ **Sound Like Me** = `Rewrite::MyStyle`, `assist-rewrite-mystyle`, เฉพาะเมื่อ
  account ที่เมลนี้ส่งออกมี style guide: `style_of` = `Setup::style(style::kept_under(store, draft.from))`) แล้วตามด้วย Translate To › (`Rewrite::Translate(Language)`, เมนูย่อยของ
  `Language::ALL`; state ของเมนู = `Rewrites`: Closed / Open / Languages) โดยภาษาของเมลที่กำลังตอบขึ้นเป็นรายการตรง ๆ
  ("Translate to Japanese") เมื่อข้อความของผู้ใช้ยังไม่ได้อยู่ในภาษานั้น (`likely_language`: อ่านทั้งฉบับที่ quote ซึ่งแพงในเมลยาว เมนูจึงทำรายการเฉพาะตอนเปิด ไม่ใช่ทุกตัวอักษรที่พิมพ์). body อ่านอย่างเดียวระหว่างรอ; ใส่เป็น undo group เดียว (⌘Z คืนทั้งก้อน) แล้วเลือก
  ข้อความใหม่ไว้; body เปลี่ยนระหว่างรอ (`before` ≠ ตอนนี้) → `Problem::Changed` ไม่ทับสิ่งที่ผู้ใช้พิมพ์; Stop = ทิ้งคำตอบ.
  คำสั่งที่พิมพ์ไว้อยู่จนคำตอบถูกใส่จริง (ล้มหรือ Stop แล้วลองใหม่ได้โดยไม่ต้องพิมพ์ซ้ำ) และ Return ในช่องคำสั่งทำงานเมื่อปุ่ม Write
  กดได้เท่านั้น (`can_write`). คีย์ส่งเมล (⌘Return, ⇧⌘D) ในช่องคำสั่งก็คือ Write: `Assist::is_told` บอกว่าคีย์เป็นของใคร และข้อความที่กำลังถูกเขียน[ยังส่งไม่ได้](../writing/leaving.md)
  - รูปแบบของข้อความไม่หายไปกับคำเดิม (`ore_core::formatting::written_over`): สิ่งที่ส่งให้ model คือ `Formatting::marked_up` (ลิงก์
    เป็น `[คำ](address)`) และคำตอบใส่ผ่าน `Formatting::written_over` → `Writing::write_over`: ลิงก์กลับมาตาม address, รูปตามชื่อ
    (model ทำตกไว้ → ต่อท้าย ไม่หาย), ตัวหนาและ mark อื่นตามคำที่ยังอยู่, รายการเมื่อจำนวนบรรทัดเท่าเดิมหรือทุกบรรทัดเป็นแบบเดียวกัน
  - ข้อความที่ยาวเกิน `MOST_READ` ไม่ถูกตัดแล้วแทนทั้งก้อน: `Task::reads_all_it_replaces` เป็นเท็จ → ไม่ถาม บอกให้เลือกทีละส่วน
    (`Failure::TooLong`) เหมือนคำตอบที่มาไม่จบ (`CutShort`)
- **เขียนแบบฉัน (`ore_ai::style`, `settings/ai/style`)** — style เป็นของ **account**: style guide สั้น ๆ (ข้อความล้วน ไม่เกิน
  `MOST_GUIDE` = 1,200 ตัวอักษร) เก็บใน `Setup::styles` ใต้ address ของ account (`Change::Style { address, guide }`, prefs
  `ai.styles`; ว่าง = ลบ); alias ของ account ใช้ guide เดียวกัน (`style::kept_under(store, from)`). ไม่มีอะไรถูกเรียนเอง: section
  **Writing Style** ของ Settings › AI บอกก่อนว่าจะส่งอะไร ("Ore sends {provider} the newest 30 messages you sent from an
  account, once, and keeps only the short guide…", `settings-ai-style-about`) แล้วมีแถวต่อ account
  (`settings-ai-style-{id}-{state|learn|stop|dismiss|edit|guide|remove}`): **Learn from Sent Mail** →
  `SettingsHost::learn_style(id) -> AskId` → `App::learn_style`: `style::sent(store, id)` = ฉบับใหม่สุดไม่เกิน `MOST_SAMPLES`
  (30) ใน Sent ของ account ที่ส่งจาก address ของมันเอง (ไม่ใช่ draft) → `Assistant::learn_style` ฝากไว้ใน `Reads`
  (`About::Style`) จน body มา (ไม่มี → preview) → `style::samples` (ข้อความล้วนของส่วนที่เขียนเอง, ฉบับละไม่เกิน
  `MOST_OF_A_SAMPLE`, คั่นด้วย `---`) → `Task::LearnStyle { samples }` (`<emails>`, "Describe the style only") ด้วย
  `Purpose::Style` (Stop ได้เหมือนแชต) → `settings::style_learned(host, ask, Result<String, Unlearned>)` → `style::guide`
  (ตัด Markdown เหลือบรรทัดล้วน) เก็บแล้วเปิด editor ให้อ่าน. state machine `Learning`: Idle → Working { account, ask } →
  Idle (เก็บ guide = `Effect::Keep`) | Failed { account, why } (`Unlearned::TooFew` เมื่อเมลที่พูดอะไรมีไม่ถึง
  `FEWEST_SAMPLES` = 3, หรือ `Failed(Failure)`; Try Again / OK); `step(&mut Learning, Event) -> (Effect, changed)`; เรียนทีละ
  account, Stop → `Effect::Stop(ask)` → `SettingsHost::stop_learning` (เมลที่ยังไม่อ่านถูกปล่อย, connection ปิด), คำตอบที่มาทีหลัง
  ไม่ตรง `AskId` → ไม่สนใจ. ปุ่ม Learn ปิดอยู่พร้อมเหตุผลเมื่อผู้ช่วยยังไม่ Ready ("Finish setting up the assistant above…") หรือ
  account ส่งเมลยังไม่ถึง 3 ฉบับ ("Too little mail sent from this account…"). guide เป็นของผู้ใช้: `writing_area` 8 บรรทัด
  (`Styles::editing`) เก็บทุกครั้งที่พิมพ์, **Remove** ลบ, Learn Again เขียนทับ. ใช้ที่: Write ของ composer และ draft ของแชต
  (`Context::style` / `Question::style` → "write as this guide describes", model อ่านไม่เกิน `MOST_STYLE` = 2,000 ตัวอักษร) และ
  Rewrite › Sound Like Me
- **app (`app/assistant`)** — `Assistant::ask(Purpose, Task) -> AskId`: ยังไม่ Ready → `NotSetUp` ทันที; worker เริ่มไม่ได้ →
  คำตอบล้มทันทีแทนการค้าง. `poll_assistant` ส่งคำตอบตาม `Purpose` (`reader::summarized`, `reader::translated`,
  `composer::assisted`, `assistant::answered`, `settings::style_learned`), ขอรายชื่อ model เมื่อหน้า AI ต้องการ (`settings::wants_models`), รับผลของ keep/forget; `is_settled` รอ
  `Assistant::is_idle` (รวมคำถามที่ยังรออ่านเมล). `Outside::own` = `Http` ของ Ore + `SystemKeychain`, `Outside::memory` =
  `Offline` + `MemoryKeychain`; scene `settings-ai`, `settings-ai-claude`, `settings-ai-style` (เรียน style ของ account Work แล้วเปิด
  guide; section อยู่ใต้ fold ของหน้า — ดูด้วย `--script` ที่ scroll หน้า), `settings-ai-compatible`, `reading-summary`,
  `reading-summary-message`, `reading-translated`, `compose-assist`, `assistant`, `assistant-chat`, `assistant-adding`,
  `assistant-history` (สองแชตที่เก็บไว้ เมนูประวัติเปิดอยู่), `assistant-taking` (เมลที่ลากมาค้างอยู่เหนือแผง),
  `assistant-files` (ไฟล์หนึ่งเพิ่มแล้ว อีกไฟล์เป็นชิปแนะนำและอยู่ในรายการ `@`) ใช้ provider ของ demo ใน memory
  (ดูว่า request ทำงานกับอะไรจาก tag ที่ขึ้นบรรทัดของตัวเอง: `<mail>`, `<text>`, `<emails>`). demo มีเมลที่ account Work ส่งเอง
  3 ฉบับ (พอให้เรียน style) และ Personal 1 ฉบับ (แถวของมันบอกว่ายังน้อยเกินไป)
