//! Key code tables. The wire format uses Linux evdev key codes everywhere.

use eframe::egui::Key;

pub const KEY_LEFTCTRL: u32 = 29;
pub const KEY_LEFTSHIFT: u32 = 42;
pub const KEY_LEFTALT: u32 = 56;
pub const KEY_LEFTMETA: u32 = 125;
pub const KEY_BACKSPACE: u32 = 14;

pub fn evdev_from_egui(k: Key) -> Option<u32> {
    use Key::*;
    Some(match k {
        Escape => 1,
        Num1 => 2,
        Num2 => 3,
        Num3 => 4,
        Num4 => 5,
        Num5 => 6,
        Num6 => 7,
        Num7 => 8,
        Num8 => 9,
        Num9 => 10,
        Num0 => 11,
        Minus => 12,
        Equals => 13,
        Backspace => 14,
        Tab => 15,
        Q => 16,
        W => 17,
        E => 18,
        R => 19,
        T => 20,
        Y => 21,
        U => 22,
        I => 23,
        O => 24,
        P => 25,
        OpenBracket => 26,
        CloseBracket => 27,
        Enter => 28,
        A => 30,
        S => 31,
        D => 32,
        F => 33,
        G => 34,
        H => 35,
        J => 36,
        K => 37,
        L => 38,
        Semicolon => 39,
        Quote => 40,
        Backtick => 41,
        Backslash => 43,
        Z => 44,
        X => 45,
        C => 46,
        V => 47,
        B => 48,
        N => 49,
        M => 50,
        Comma => 51,
        Period => 52,
        Slash => 53,
        Space => 57,
        F1 => 59,
        F2 => 60,
        F3 => 61,
        F4 => 62,
        F5 => 63,
        F6 => 64,
        F7 => 65,
        F8 => 66,
        F9 => 67,
        F10 => 68,
        F11 => 87,
        F12 => 88,
        Home => 102,
        ArrowUp => 103,
        PageUp => 104,
        ArrowLeft => 105,
        ArrowRight => 106,
        End => 107,
        ArrowDown => 108,
        PageDown => 109,
        Insert => 110,
        Delete => 111,
        _ => return None,
    })
}

/// X11 keysym for a character (used for portal text injection).
pub fn keysym_for_char(ch: char) -> i32 {
    match ch {
        '\n' => 0xff0d,
        '\t' => 0xff09,
        '\u{8}' => 0xff08,
        c if (c as u32) < 0x100 => c as i32,
        c => 0x0100_0000 | c as i32,
    }
}

#[cfg(windows)]
pub mod win {
    /// evdev -> Windows scan code (set 1). Extended keys have bit 0x100.
    pub fn scancode(evdev: u32) -> Option<u16> {
        Some(match evdev {
            1..=83 => evdev as u16, // evdev 1..83 equals set-1 scan codes
            87 => 0x57,
            88 => 0x58,
            96 => 0x11c,  // KP enter
            97 => 0x11d,  // right ctrl
            98 => 0x135,  // KP /
            100 => 0x138, // right alt
            102 => 0x147, // home
            103 => 0x148, // up
            104 => 0x149, // page up
            105 => 0x14b, // left
            106 => 0x14d, // right
            107 => 0x14f, // end
            108 => 0x150, // down
            109 => 0x151, // page down
            110 => 0x152, // insert
            111 => 0x153, // delete
            125 => 0x15b, // left meta
            126 => 0x15c, // right meta
            127 => 0x15d, // menu
            _ => return None,
        })
    }
    /// Windows scan code (with 0x100 for extended) -> evdev.
    pub fn evdev(scan: u16) -> Option<u32> {
        if scan < 0x100 {
            return match scan {
                1..=83 => Some(scan as u32),
                0x57 => Some(87),
                0x58 => Some(88),
                _ => None,
            };
        }
        (1..200).find(|&e| scancode(e) == Some(scan))
    }
}
