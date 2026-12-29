use loopwin_core::geometry::{Rect, Screen};
use loopwin_core::hidpp::Mouse;
use loopwin_core::report::{Pointer, Report, Windows, device_ids, form, mouse_form};

fn report() -> Report {
    let screen = Rect::new(0.0, 0.0, 2560.0, 1440.0);
    Report {
        version: "0.5.0".into(),
        windows: Windows { build: 26100, revision: 4061, release: "24H2".into() },
        screens: vec![Screen { id: 1, bounds: screen, work_area: screen, scale: 1.5 }],
        click_trigger: "Logitech mode shift button".into(),
        hold_trigger: String::new(),
        logitech: Some(vec![Mouse {
            name: "MX Master 3".into(),
            direct: false,
            hidden: vec![0xC4, 0x123],
            others: vec![0x50, 0xD7],
        }]),
        pointers: vec![Pointer { vendor: 0x046D, product: 0xC52B, buttons: 16 }],
    }
}

#[test]
fn lists_what_helps_to_find_a_problem() {
    let expected = "\
LoopWin: 0.5.0
Windows: 11 24H2 (build 26100.4061)
Screens: 2560 x 1440 at 150%
Click trigger: Logitech mode shift button
Hold trigger: not set
Logitech mouse: MX Master 3, receiver
- hidden buttons: Logitech mode shift button (00C4), Logitech button 0123
- others: 0050, 00D7
Mice that Windows sees: 046D:C52B with 16 buttons";
    assert_eq!(report().to_string(), expected);
}

#[test]
fn says_when_there_is_nothing_to_list() {
    let nothing = Report { windows: Windows { build: 19045, ..Default::default() }, ..Default::default() };
    let text = nothing.to_string();
    assert!(text.contains("Windows: 10 (build 19045.0)"));
    assert!(text.contains("Logitech mouse: still looking"));
    assert!(text.ends_with("Mice that Windows sees: none"));
    let looked = Report { logitech: Some(vec![]), ..nothing };
    assert!(looked.to_string().contains("Logitech mouse: none with extra buttons found"));
}

#[test]
fn fills_in_the_form() {
    let url = form("A: 1 & 2%\n- ä");
    let start = "https://github.com/jasonr26/loop_win_rust/issues/new?template=problem.yml&details=";
    assert_eq!(url, format!("{start}A%3A%201%20%26%202%25%0A-%20%C3%A4"));
}

#[test]
fn a_long_report_still_opens() {
    let mut long = report();
    long.pointers = vec![long.pointers[0]; 100];
    let url = form(&long.to_string());
    assert!(url.len() <= 2000);
    assert!(url.contains("MX%20Master%203"));
}

#[test]
fn reads_only_the_maker_and_model_from_a_path() {
    let usb = r"\\?\HID#VID_046D&PID_C52B&MI_01&Col01#8&1f2e3d4c&0&0000#{378de44c-56ef-11d1-bc8c-00a0c91405dd}";
    let classic = r"\\?\HID#{00001124-0000-1000-8000-00805f9b34fb}_VID&0002046d_PID&b012&Col01#9&1&0&0000#{378de44c}";
    let low_energy = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&02046d_PID&b023_REV&0015_f1a2b3c4d5e6#a";
    assert_eq!(device_ids(usb), Some((0x046D, 0xC52B)));
    assert_eq!(device_ids(classic), Some((0x046D, 0xB012)));
    assert_eq!(device_ids(low_energy), Some((0x046D, 0xB023)));
    assert_eq!(device_ids(r"\\?\Root#RDP_MOU#0000#{378de44c}"), None);
    assert_eq!(device_ids("VID_ä&PID_1"), None);
}

#[test]
fn a_mouse_report_is_only_about_the_mouse() {
    let details = report().mouse_details();
    let expected = "\
LoopWin: 0.5.0
Windows: 11 24H2 (build 26100.4061)
Logitech mouse: MX Master 3, receiver
- hidden buttons: Logitech mode shift button (00C4), Logitech button 0123
- others: 0050, 00D7
Mice that Windows sees: 046D:C52B with 16 buttons";
    assert_eq!(details, expected);
    let start = "https://github.com/jasonr26/loop_win_rust/issues/new?template=mouse.yml";
    let url = mouse_form(Some("MX Master 3"), &details);
    let name = "Logitech%20MX%20Master%203";
    assert!(url.starts_with(&format!("{start}&title=Mouse%3A%20{name}&mouse={name}&details=LoopWin")), "{url}");
    assert_eq!(mouse_form(None, "A"), format!("{start}&details=A"));
}
