# Changes against rust-glass 0.5.1

Vendored from https://github.com/MasterKPG/rust-glass (MIT OR Apache-2.0).

## The window is glass

- `Options::see_through` and `Options::decorations`; `Context::window` tells whether the
  system can do it, and whether the window is maximized or focused (`app.rs`, `context.rs`).
- The renderer keeps an alpha channel in that case. Glass passes on the part of the light
  it does not know, the desktop, with the same curve as the part it knows: `thru` in
  `glass.wgsl`, `out_alpha.wgsl` (dual source blending), `gpu/mod.rs`. Opaque windows use
  `out.wgsl` and look as before.
- On Windows this draws with DirectX 12 into a DirectComposition visual.
- `HostCommand::{Drag, Minimize, ToggleMaximize, WindowMenu, RequestClose}` for a title bar
  of the app's own. The edges of a window without decorations resize it.
- `App::woken` runs after every wake, also while the window is hidden or minimized and there
  are no frames. `App::minimized` tells that the window was minimized.
- `WindowState::place` is where the window is when it is neither maximized nor minimized;
  `WindowState::system_dark` follows the theme of the system.
- `Headless::see_through`.
- A window appears where `App::window_created` put it, also on X11.

## Widgets

- `Theme::max_corner`: one limit for the corner radius of every widget.
- Buttons in the items of `Ui::drag_source` and `Ui::reorder` can be clicked. The area of the
  item lay above them and took every click.
- A click with the wheel lets a `ScrollArea` follow the pointer, as in browsers:
  `Event::MiddleDown`, `Event::MiddleUp`, `widgets/pan.rs`.
- `ScrollArea::row_gap`; `bar_inset` below 0 puts the bars beside the content.
- `PageDots::height`; its glass is a drop.
- `SplitButton::leftward`, `id` and `is_open`.
- `Theme::toast_top`. Long toasts wrap and stay longer, 12 seconds at most. A click puts a toast away,
  and it stays while the pointer is on it.
- `Corner::drop`: fully round whatever `max_corner` says. Thumbs, lenses, the lifted tab bar
  selection and the drops of `SplitButton` use it.
- `popup_break` parts a popup into panes. They form as one drop and come apart; a context
  menu grows out of a drop under the pointer.
- The item under the pointer in a menu has a clear lens that glides from item to item.
- Modals, sheets and context menus with a preview blur what is behind them.
- `Context::pointer_on` tells whether the pointer is on a layer.
- `SplitButton::{upward, material}`: `upward` lets the drops rise and stretches each to hold its
  label. A click anywhere else closes it.
- `TabBar::{size, again, bud}`: `bud` lets a round button part from either end of the bar like a drop.
- `SplitButton::{size, labels}`; `Segmented::width` holds also in a row pushed to the right.
- `Window` has its title on the left and its buttons on the right.
- The response of a `DatePicker` is `clicked` when a day was.
- `Context::popup_is_open`. `Context::just_clicked` tells what was clicked, for a question that
  grows out of it.
- The menu of a `ContextMenu` with a preview is centered below it.
- `popup_break` works in the menu of a `ContextMenu` with a preview too.
- The icons of `TabBar` are as light as the other icons, and all keep the lines of 0.5.0.
- `TextEdit::grab` for the first field of a dialog.
- A click raises only layers of `Order::Window`; pages, bars and menus keep their order.
- `scroll_by` moves a scroll area as the wheel does. `Context::scrolled` says which one moved and how far.

- `Ui::lift` draws a widget on another layer while its input stays where it was.
- `Theme::trail`: the finished picture bends where the pointer went, as a soft LCD (`Trail::Lcd`) or as hot
  air (`Trail::Heat`). `trail.rs` keeps the way, `warp.wgsl` draws over the present copy only around it, so
  nothing of the scene is drawn again.

## Speed

- `start.rs`: `Graphics::prepare` sets up the GPU, compiles every pipeline on a thread of its
  own and reads the fonts of the system while the app starts; `run_with` takes it over. The
  log has one line that tells where the time until the first frame went.
- Windows compiles shaders with FXC, which is slow and keeps nothing. `../wgpu-hal` is
  wgpu-hal 30.0.2 with one addition, `dx12::SHADER_STORE` in `dx12/shader_compilation.rs`:
  bytecode is kept in the folder given to `Graphics::prepare` and used again for the same
  source. Its examples and tests are left out. `[patch.crates-io]` in the workspace uses it.
- Shaders without the counters that end endless loops; ours end by themselves.
- `Pixels` and `Context::add_pixels`: smaller versions of an image are made on a thread.
- The light does not move with the wheel any more. It made every frame of a scroll, and half
  a second after it, draw and blur the whole window again.
- Glass without a shadow does not push later shapes into another pass.
- `Look` in `gpu/mod.rs`: what moved by less than an eighth of a pixel, or changed less than a color
  of 8 bits shows, does not count as changed. The last way of every spring drew the window again.
- A scroll bar fades in four steps.
- With `Theme::reduce_motion` nothing moves at all, scrolling with the wheel included.
- Any uncaught error of the GPU counts as a lost device, so the graphics are set up again.

- The short shader for the middle of large shapes (`fs_flat`) and the haze know see-through windows,
  and leave out what lies on a card.

## The rest

- `Key::Function` for F1 to F12.
- `Event::Press` and `Input::presses`: the physical key of every press, to record shortcuts.
  `Event::BackDown` and `Input::back`: the back button of the mouse.
- A minimized window without a frame of the system has a size on Windows. `App::minimized` is called
  all the same, nothing is drawn, and its place is not taken for the one of the window.
- `run_beside`: a second window with an app of its own on the same graphics device. `App::moved` tells
  that a window has another place, also while it is dragged.
- A hidden window draws nothing on Windows: the display takes no frames of it.
- `App::takes_keys`: the app can leave alone keys it presses itself for another program.
- `TextEdit` is still `focused` in the frame Enter leaves it, so that the caller sees it.
- `headless::Blind`: runs an app without a GPU, for tests that click.
- `Painter::image_tilted`: an image on a card that leans in perspective, for the shader alone.
- `Painter::add_card`: a mask that lets everything painted with it, glass and text too, lean with
  such a card, and come nearer than it.
- The edge of such an image lights up near the pointer and shines a little past it.
- `Painter::edge_light`: the same light on the edge of any shape.
- `Tilt::seen`: where a part of a leaning card is on the screen, for clicks.
- `TabBar::pitch`, `pitch_of`, `size_with`: tabs stand further apart when their names are long.
- Menus, submenus and `ComboBox` scroll when the window is less tall; `ComboBox::columns`.
- More icons, at the top of `icon.rs`.
- `Theme::hands`: hands as the mouse pointer, sharp at the scale of the screen. They, the keys and the
  buttons of a controller in `icon.rs` are from Input Prompts by Kenney (kenney.nl, CC0).
- `TextEngine::use_fonts`: the app names its fonts and each is read when a letter needs it. Fonts of
  the system are not used at all.
- Text read from the right (Arabic, Hebrew) starts at the left of its box like every other label,
  is as wide as its letters, and its caret is on the right side of a letter.
- `TextEngine::new` no longer shapes text, so a system without fonts works once `setup`
  adds some.

To take a newer version, merge it: the old release is the base, this folder and the new
release are the two sides. A newer
wgpu needs the matching wgpu-hal with the same addition.
