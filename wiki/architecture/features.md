---
sources:
  - apps/desktop/src/hosts.rs
---

# Feature pattern

feature ทุกตัวหน้าตาเดียวกัน:

```rust
pub trait SidebarHost: 'static {               // สิ่งที่ feature ต้องการจาก app — เท่านั้น
    fn store(&self) -> &MailStore;
    fn selected_scope(&self) -> Scope;
    fn select_scope(&mut self, scope: Scope, tx: &mut Tx);
}

pub fn view<H: SidebarHost>(host: &H, scheme: &Scheme, footer: Option<El>) -> El   // generic เฉพาะที่ขอบ callback ของ El
```

(`SidebarHost` จริงมี `arrangement` / `arrangement_mut` / `keep_arrangement` ด้วย ดู [Sidebar](../app/sidebar.md))

- handler ใน view เป็น `move |host: &mut H, tx| host.select_scope(scope, tx)` — feature ไม่รู้ว่า `H` คือ `App`
- state ที่เป็นของ feature เอง (เมื่อมี) อยู่ใน struct ของ feature แล้ว host trait คืน `&FooState` / `&mut FooState`
- feature ไม่รู้จักกัน app เป็นคนประกอบ: `outbox::view` คืน El ที่ `shell/view.rs` ส่งให้ `sidebar::view` เป็น footer;
  overlay ของแต่ละ feature (`composer::overlays`, `outbox::overlays`, `settings::overlay`, `accounts::overlay`) วางใน layer
  ของหน้าต่างตามลำดับ
- **พฤติกรรมที่มี mode/phase** (drag, request/retry, compose/send, sync) ต้องเป็น state machine ชัด ๆ:
  `enum State` ที่แต่ละ variant ถือเฉพาะข้อมูลที่ valid + `fn step(&mut State, Event) -> Effects` ที่คืน effect
  ไม่ทำเอง (`rune::machine`) — ห้ามใช้ `bool`/`Option`/timestamp หลายตัวประกอบกันแทน mode

## เพิ่ม feature ใหม่

1. `features/<id>/` → crate ชื่อ `ore-feature-<id>`, `#![forbid(unsafe_code)]`, depend ได้แค่ `ore-core`, `ore-ui`, `rune`, `rune-kit`
2. เพิ่มใน `members` และ `[workspace.dependencies]` ของ root `Cargo.toml`
3. ประกาศ `<Name>Host` trait + `view`
4. `apps/desktop/Cargo.toml` เพิ่ม dependency → `hosts.rs` หรือ `hosts/<id>.rs` เพิ่ม `impl <Name>Host for App` → ถ้าเป็น pane เพิ่ม
   `Shows` แล้ววาดใน `hosts/workspace.rs`, ไม่งั้นวางใน `shell/view.rs`
5. `scripts/arch-check.sh`
