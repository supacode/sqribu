mod systems;

use crate::{Color, ColorNames};

const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    [r, g, b, 255]
}

/// Starter palette: a neutral ramp, then short ramps around the hue circle.
#[rustfmt::skip]
pub const DEFAULT: [Color; 32] = [
    rgb(0x0e0d14), rgb(0x2a2936), rgb(0x4c4b5e), rgb(0x77778c),
    rgb(0xa5a7b8), rgb(0xcfd2dc), rgb(0xf6f6f2), rgb(0x3b1f2b),
    rgb(0x6e2a35), rgb(0xb0353c), rgb(0xe8574a), rgb(0xf79a78),
    rgb(0x5a3424), rgb(0x8f5530), rgb(0xc98242), rgb(0xf0b765),
    rgb(0xf9e08b), rgb(0x24402f), rgb(0x34703f), rgb(0x62a647),
    rgb(0xb0d65c), rgb(0x174a55), rgb(0x23838a), rgb(0x58c4b5),
    rgb(0x22305f), rgb(0x3159a6), rgb(0x4a94dd), rgb(0x92d2f2),
    rgb(0x46286b), rgb(0x7f43a3), rgb(0xc46cc4), rgb(0xf2abcf),
];

/// A palette that is always there to choose.
pub struct Preset {
    pub name: &'static str,
    /// Who made it. Empty for those of old hardware and systems.
    pub author: &'static str,
    pub colors: &'static [Color],
    /// What the first ones are called.
    pub names: &'static [&'static str],
}

impl Preset {
    pub fn color_names(&self) -> ColorNames {
        self.names.iter().map(|name| (*name).to_owned()).enumerate().collect()
    }
}

#[rustfmt::skip]
pub const PRESETS: &[Preset] = &[
    Preset { name: "Sqribu", author: "", names: &[], colors: &DEFAULT },
    Preset { name: "PICO-8", author: "Joseph White", names: &[], colors: &[
        rgb(0x000000), rgb(0x1d2b53), rgb(0x7e2553), rgb(0x008751), rgb(0xab5236), rgb(0x5f574f),
        rgb(0xc2c3c7), rgb(0xfff1e8), rgb(0xff004d), rgb(0xffa300), rgb(0xffec27), rgb(0x00e436),
        rgb(0x29adff), rgb(0x83769c), rgb(0xff77a8), rgb(0xffccaa),
    ] },
    Preset { name: "DB16", author: "Richard “DawnBringer” Fhager", names: &[], colors: &[
        rgb(0x140c1c), rgb(0x442434), rgb(0x30346d), rgb(0x4e4a4e), rgb(0x854c30), rgb(0x346524),
        rgb(0xd04648), rgb(0x757161), rgb(0x597dce), rgb(0xd27d2c), rgb(0x8595a1), rgb(0x6daa2c),
        rgb(0xd2aa99), rgb(0x6dc2ca), rgb(0xdad45e), rgb(0xdeeed6),
    ] },
    Preset { name: "DB32", author: "Richard “DawnBringer” Fhager", names: &[], colors: &[
        rgb(0x000000), rgb(0x222034), rgb(0x45283c), rgb(0x663931), rgb(0x8f563b), rgb(0xdf7126),
        rgb(0xd9a066), rgb(0xeec39a), rgb(0xfbf236), rgb(0x99e550), rgb(0x6abe30), rgb(0x37946e),
        rgb(0x4b692f), rgb(0x524b24), rgb(0x323c39), rgb(0x3f3f74), rgb(0x306082), rgb(0x5b6ee1),
        rgb(0x639bff), rgb(0x5fcde4), rgb(0xcbdbfc), rgb(0xffffff), rgb(0x9badb7), rgb(0x847e87),
        rgb(0x696a6a), rgb(0x595652), rgb(0x76428a), rgb(0xac3232), rgb(0xd95763), rgb(0xd77bba),
        rgb(0x8f974a), rgb(0x8a6f30),
    ] },
    Preset { name: "Endesga 16", author: "ENDESGA Studios", names: &[], colors: &[
        rgb(0xe4a672), rgb(0xb86f50), rgb(0x743f39), rgb(0x3f2832), rgb(0x9e2835), rgb(0xe53b44),
        rgb(0xfb922b), rgb(0xffe762), rgb(0x63c64d), rgb(0x327345), rgb(0x193d3f), rgb(0x4f6781),
        rgb(0xafbfd2), rgb(0xffffff), rgb(0x2ce8f4), rgb(0x0484d1),
    ] },
    Preset { name: "Endesga 32", author: "ENDESGA Studios", names: &[], colors: &[
        rgb(0xbe4a2f), rgb(0xd87644), rgb(0xead4aa), rgb(0xe4a672), rgb(0xb86f50), rgb(0x743f39),
        rgb(0x3f2832), rgb(0x9e2835), rgb(0xe43b44), rgb(0xf77622), rgb(0xfeae34), rgb(0xfee761),
        rgb(0x63c74d), rgb(0x3e8948), rgb(0x265c42), rgb(0x193c3e), rgb(0x124e89), rgb(0x0095e9),
        rgb(0x2ce8f5), rgb(0xffffff), rgb(0xc0cbdc), rgb(0x8b9bb4), rgb(0x5a6988), rgb(0x3a4466),
        rgb(0x262b44), rgb(0xff0044), rgb(0x181425), rgb(0x68386c), rgb(0xb55088), rgb(0xf6757a),
        rgb(0xe8b796), rgb(0xc28569),
    ] },
    Preset { name: "AAP-64", author: "Adigun Polack", names: &[], colors: &[
        rgb(0x060608), rgb(0x141013), rgb(0x3b1725), rgb(0x73172d), rgb(0xb4202a), rgb(0xdf3e23),
        rgb(0xfa6a0a), rgb(0xf9a31b), rgb(0xffd541), rgb(0xfffc40), rgb(0xd6f264), rgb(0x9cdb43),
        rgb(0x59c135), rgb(0x14a02e), rgb(0x1a7a3e), rgb(0x24523b), rgb(0x122020), rgb(0x143464),
        rgb(0x285cc4), rgb(0x249fde), rgb(0x20d6c7), rgb(0xa6fcdb), rgb(0xffffff), rgb(0xfef3c0),
        rgb(0xfad6b8), rgb(0xf5a097), rgb(0xe86a73), rgb(0xbc4a9b), rgb(0x793a80), rgb(0x403353),
        rgb(0x242234), rgb(0x221c1a), rgb(0x322b28), rgb(0x71413b), rgb(0xbb7547), rgb(0xdba463),
        rgb(0xf4d29c), rgb(0xdae0ea), rgb(0xb3b9d1), rgb(0x8b93af), rgb(0x6d758d), rgb(0x4a5462),
        rgb(0x333941), rgb(0x422433), rgb(0x5b3138), rgb(0x8e5252), rgb(0xba756a), rgb(0xe9b5a3),
        rgb(0xe3e6ff), rgb(0xb9bffb), rgb(0x849be4), rgb(0x588dbe), rgb(0x477d85), rgb(0x23674e),
        rgb(0x328464), rgb(0x5daf8d), rgb(0x92dcba), rgb(0xcdf7e2), rgb(0xe4d2aa), rgb(0xc7b08b),
        rgb(0xa08662), rgb(0x796755), rgb(0x5a4e44), rgb(0x423934),
    ] },
    Preset { name: "ARNE 16", author: "Arne Niklas Jansson", names: &[], colors: &[
        rgb(0x000000), rgb(0x9d9d9d), rgb(0xffffff), rgb(0xbe2633), rgb(0xe06f8b), rgb(0x493c2b),
        rgb(0xa46422), rgb(0xeb8931), rgb(0xf7e26b), rgb(0x2f484e), rgb(0x44891a), rgb(0xa3ce27),
        rgb(0x1b2632), rgb(0x005784), rgb(0x31a2f2), rgb(0xb2dcef),
    ] },
    Preset { name: "Zughy 32", author: "Zughy", names: &[], colors: &[
        rgb(0x472d3c), rgb(0x5e3643), rgb(0x7a444a), rgb(0xa05b53), rgb(0xbf7958), rgb(0xeea160),
        rgb(0xf4cca1), rgb(0xb6d53c), rgb(0x71aa34), rgb(0x397b44), rgb(0x3c5956), rgb(0x302c2e),
        rgb(0x5a5353), rgb(0x7d7071), rgb(0xa0938e), rgb(0xcfc6b8), rgb(0xdff6f5), rgb(0x8aebf1),
        rgb(0x28ccdf), rgb(0x3978a8), rgb(0x394778), rgb(0x39314b), rgb(0x564064), rgb(0x8e478c),
        rgb(0xcd6093), rgb(0xffaeb6), rgb(0xf4b41b), rgb(0xf47e1b), rgb(0xe6482e), rgb(0xa93b3b),
        rgb(0x827094), rgb(0x4f546b),
    ] },
    Preset { name: "Game Boy", author: "", names: &[], colors: &[
        rgb(0x9bbc0f), rgb(0x8bac0f), rgb(0x306230), rgb(0x0f380f),
    ] },
    Preset { name: "Game Boy Color", author: "", names: &[], colors: systems::GAME_BOY_COLOR },
    Preset { name: "Virtual Boy", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x550000), rgb(0xaa0000), rgb(0xff0000),
    ] },
    Preset { name: "NES", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x797979), rgb(0xa2a2a2), rgb(0x305182), rgb(0x4192c3), rgb(0x61d3e3),
        rgb(0xa2fff3), rgb(0x306141), rgb(0x49a269), rgb(0x71e392), rgb(0xa2ffcb), rgb(0x386d00),
        rgb(0x49aa10), rgb(0x71f341), rgb(0xa2f3a2), rgb(0x386900), rgb(0x51a200), rgb(0x9aeb00),
        rgb(0xcbf382), rgb(0x495900), rgb(0x8a8a00), rgb(0xebd320), rgb(0xfff392), rgb(0x794100),
        rgb(0xc37100), rgb(0xffa200), rgb(0xffdba2), rgb(0xa23000), rgb(0xe35100), rgb(0xff7930),
        rgb(0xffcbba), rgb(0xb21030), rgb(0xdb4161), rgb(0xff61b2), rgb(0xffbaeb), rgb(0x9a2079),
        rgb(0xdb41c3), rgb(0xf361ff), rgb(0xe3b2ff), rgb(0x6110a2), rgb(0x9241f3), rgb(0xa271ff),
        rgb(0xc3b2ff), rgb(0x2800ba), rgb(0x4141ff), rgb(0x5182ff), rgb(0xa2baff), rgb(0x2000b2),
        rgb(0x4161fb), rgb(0x61a2ff), rgb(0x92d3ff), rgb(0xb2b2b2), rgb(0xebebeb), rgb(0xffffff),
    ] },
    Preset { name: "Master System", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x550000), rgb(0xaa0000), rgb(0xff0000), rgb(0x005500), rgb(0x555500),
        rgb(0xaa5500), rgb(0xff5500), rgb(0x00aa00), rgb(0x55aa00), rgb(0xaaaa00), rgb(0xffaa00),
        rgb(0x00ff00), rgb(0x55ff00), rgb(0xaaff00), rgb(0xffff00), rgb(0x000055), rgb(0x550055),
        rgb(0xaa0055), rgb(0xff0055), rgb(0x005555), rgb(0x555555), rgb(0xaa5555), rgb(0xff5555),
        rgb(0x00aa55), rgb(0x55aa55), rgb(0xaaaa55), rgb(0xffaa55), rgb(0x00ff55), rgb(0x55ff55),
        rgb(0xaaff55), rgb(0xffff55), rgb(0x0000aa), rgb(0x5500aa), rgb(0xaa00aa), rgb(0xff00aa),
        rgb(0x0055aa), rgb(0x5555aa), rgb(0xaa55aa), rgb(0xff55aa), rgb(0x00aaaa), rgb(0x55aaaa),
        rgb(0xaaaaaa), rgb(0xffaaaa), rgb(0x00ffaa), rgb(0x55ffaa), rgb(0xaaffaa), rgb(0xffffaa),
        rgb(0x0000ff), rgb(0x5500ff), rgb(0xaa00ff), rgb(0xff00ff), rgb(0x0055ff), rgb(0x5555ff),
        rgb(0xaa55ff), rgb(0xff55ff), rgb(0x00aaff), rgb(0x55aaff), rgb(0xaaaaff), rgb(0xffaaff),
        rgb(0x00ffff), rgb(0x55ffff), rgb(0xaaffff), rgb(0xffffff),
    ] },
    Preset { name: "Commodore 64", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0xffffff), rgb(0x883932), rgb(0x67b6bd), rgb(0x8b3f96), rgb(0x55a049),
        rgb(0x40318d), rgb(0xbfce72), rgb(0x8b5429), rgb(0x574200), rgb(0xb86962), rgb(0x505050),
        rgb(0x787878), rgb(0x94e089), rgb(0x7869c4), rgb(0x9f9f9f),
    ] },
    Preset { name: "Commodore VIC-20", author: "", names: &[], colors: systems::VIC_20 },
    Preset { name: "Commodore Plus/4", author: "", names: &[], colors: systems::PLUS_4 },
    Preset { name: "ZX Spectrum", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x0000c0), rgb(0xc00000), rgb(0xc000c0), rgb(0x00c000), rgb(0x00c0c0),
        rgb(0xc0c000), rgb(0xc0c0c0), rgb(0x0000ff), rgb(0xff0000), rgb(0xff00ff), rgb(0x00ff00),
        rgb(0x00ffff), rgb(0xffff00), rgb(0xffffff),
    ] },
    Preset { name: "Amstrad CPC", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x000080), rgb(0x0000ff), rgb(0x800000), rgb(0x800080), rgb(0x8000ff),
        rgb(0xff0000), rgb(0xff0080), rgb(0xff00ff), rgb(0x008000), rgb(0x008080), rgb(0x0080ff),
        rgb(0x808000), rgb(0x808080), rgb(0x8080ff), rgb(0xff8000), rgb(0xff8080), rgb(0xff80ff),
        rgb(0x00ff00), rgb(0x00ff80), rgb(0x00ffff), rgb(0x80ff00), rgb(0x80ff80), rgb(0x80ffff),
        rgb(0xffff00), rgb(0xffff80), rgb(0xffffff),
    ] },
    Preset { name: "MSX", author: "", names: &[], colors: systems::MSX },
    Preset { name: "MSX2", author: "", names: &[], colors: systems::MSX_2 },
    Preset { name: "Atari 2600 NTSC", author: "", names: &[], colors: systems::ATARI_2600 },
    Preset { name: "Atari 2600 PAL", author: "", names: &[], colors: systems::ATARI_2600_PAL },
    Preset { name: "Apple II", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x6c2940), rgb(0x403578), rgb(0xd93cf0), rgb(0x135740), rgb(0x808080),
        rgb(0x2697f0), rgb(0xbfb4f8), rgb(0x404b07), rgb(0xd9680f), rgb(0xeca8bf), rgb(0x26c30f),
        rgb(0xbfca87), rgb(0x93d6bf), rgb(0xffffff),
    ] },
    Preset { name: "CGA", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x0000aa), rgb(0x00aa00), rgb(0x00aaaa), rgb(0xaa0000), rgb(0xaa00aa),
        rgb(0xaa5500), rgb(0xaaaaaa), rgb(0x555555), rgb(0x5555ff), rgb(0x55ff55), rgb(0x55ffff),
        rgb(0xff5555), rgb(0xff55ff), rgb(0xffff55), rgb(0xffffff),
    ] },
    Preset { name: "CGA Green, Red and Brown", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x00aa00), rgb(0xaa0000), rgb(0xaa5500),
    ] },
    Preset { name: "CGA Green, Red and Yellow", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x55ff55), rgb(0xff5555), rgb(0xffff55),
    ] },
    Preset { name: "CGA Cyan and Magenta", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x00aaaa), rgb(0xaa00aa), rgb(0xaaaaaa),
    ] },
    Preset { name: "CGA Bright Cyan and Magenta", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x55ffff), rgb(0xff55ff), rgb(0xffffff),
    ] },
    Preset { name: "CGA Cyan and Red", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x00aaaa), rgb(0xaa0000), rgb(0xaaaaaa),
    ] },
    Preset { name: "CGA Bright Cyan and Red", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x55ffff), rgb(0xff5555), rgb(0xffffff),
    ] },
    Preset { name: "VGA", author: "", names: &[], colors: systems::VGA },
    Preset { name: "Teletext", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x0000ff), rgb(0xff0000), rgb(0xff00ff), rgb(0x00ff00), rgb(0x00ffff),
        rgb(0xffff00), rgb(0xffffff),
    ] },
    Preset { name: "Windows 16", author: "", names: &[], colors: &[
        rgb(0x000000), rgb(0x820000), rgb(0x008200), rgb(0x828200), rgb(0x000082), rgb(0x820082),
        rgb(0x008282), rgb(0xc3c3c3), rgb(0x828282), rgb(0xff0000), rgb(0x00ff00), rgb(0xffff00),
        rgb(0x0000ff), rgb(0xff00ff), rgb(0x00ffff), rgb(0xffffff),
    ] },
    Preset { name: "Web Safe", author: "", names: &[], colors: &[
        rgb(0xffffff), rgb(0xffffcc), rgb(0xffff99), rgb(0xffff66), rgb(0xffff33), rgb(0xffff00),
        rgb(0xffccff), rgb(0xffcccc), rgb(0xffcc99), rgb(0xffcc66), rgb(0xffcc33), rgb(0xffcc00),
        rgb(0xff99ff), rgb(0xff99cc), rgb(0xff9999), rgb(0xff9966), rgb(0xff9933), rgb(0xff9900),
        rgb(0xff66ff), rgb(0xff66cc), rgb(0xff6699), rgb(0xff6666), rgb(0xff6633), rgb(0xff6600),
        rgb(0xff33ff), rgb(0xff33cc), rgb(0xff3399), rgb(0xff3366), rgb(0xff3333), rgb(0xff3300),
        rgb(0xff00ff), rgb(0xff00cc), rgb(0xff0099), rgb(0xff0066), rgb(0xff0033), rgb(0xff0000),
        rgb(0xccffff), rgb(0xccffcc), rgb(0xccff99), rgb(0xccff66), rgb(0xccff33), rgb(0xccff00),
        rgb(0xccccff), rgb(0xcccccc), rgb(0xcccc99), rgb(0xcccc66), rgb(0xcccc33), rgb(0xcccc00),
        rgb(0xcc99ff), rgb(0xcc99cc), rgb(0xcc9999), rgb(0xcc9966), rgb(0xcc9933), rgb(0xcc9900),
        rgb(0xcc66ff), rgb(0xcc66cc), rgb(0xcc6699), rgb(0xcc6666), rgb(0xcc6633), rgb(0xcc6600),
        rgb(0xcc33ff), rgb(0xcc33cc), rgb(0xcc3399), rgb(0xcc3366), rgb(0xcc3333), rgb(0xcc3300),
        rgb(0xcc00ff), rgb(0xcc00cc), rgb(0xcc0099), rgb(0xcc0066), rgb(0xcc0033), rgb(0xcc0000),
        rgb(0x99ffff), rgb(0x99ffcc), rgb(0x99ff99), rgb(0x99ff66), rgb(0x99ff33), rgb(0x99ff00),
        rgb(0x99ccff), rgb(0x99cccc), rgb(0x99cc99), rgb(0x99cc66), rgb(0x99cc33), rgb(0x99cc00),
        rgb(0x9999ff), rgb(0x9999cc), rgb(0x999999), rgb(0x999966), rgb(0x999933), rgb(0x999900),
        rgb(0x9966ff), rgb(0x9966cc), rgb(0x996699), rgb(0x996666), rgb(0x996633), rgb(0x996600),
        rgb(0x9933ff), rgb(0x9933cc), rgb(0x993399), rgb(0x993366), rgb(0x993333), rgb(0x993300),
        rgb(0x9900ff), rgb(0x9900cc), rgb(0x990099), rgb(0x990066), rgb(0x990033), rgb(0x990000),
        rgb(0x66ffff), rgb(0x66ffcc), rgb(0x66ff99), rgb(0x66ff66), rgb(0x66ff33), rgb(0x66ff00),
        rgb(0x66ccff), rgb(0x66cccc), rgb(0x66cc99), rgb(0x66cc66), rgb(0x66cc33), rgb(0x66cc00),
        rgb(0x6699ff), rgb(0x6699cc), rgb(0x669999), rgb(0x669966), rgb(0x669933), rgb(0x669900),
        rgb(0x6666ff), rgb(0x6666cc), rgb(0x666699), rgb(0x666666), rgb(0x666633), rgb(0x666600),
        rgb(0x6633ff), rgb(0x6633cc), rgb(0x663399), rgb(0x663366), rgb(0x663333), rgb(0x663300),
        rgb(0x6600ff), rgb(0x6600cc), rgb(0x660099), rgb(0x660066), rgb(0x660033), rgb(0x660000),
        rgb(0x33ffff), rgb(0x33ffcc), rgb(0x33ff99), rgb(0x33ff66), rgb(0x33ff33), rgb(0x33ff00),
        rgb(0x33ccff), rgb(0x33cccc), rgb(0x33cc99), rgb(0x33cc66), rgb(0x33cc33), rgb(0x33cc00),
        rgb(0x3399ff), rgb(0x3399cc), rgb(0x339999), rgb(0x339966), rgb(0x339933), rgb(0x339900),
        rgb(0x3366ff), rgb(0x3366cc), rgb(0x336699), rgb(0x336666), rgb(0x336633), rgb(0x336600),
        rgb(0x3333ff), rgb(0x3333cc), rgb(0x333399), rgb(0x333366), rgb(0x333333), rgb(0x333300),
        rgb(0x3300ff), rgb(0x3300cc), rgb(0x330099), rgb(0x330066), rgb(0x330033), rgb(0x330000),
        rgb(0x00ffff), rgb(0x00ffcc), rgb(0x00ff99), rgb(0x00ff66), rgb(0x00ff33), rgb(0x00ff00),
        rgb(0x00ccff), rgb(0x00cccc), rgb(0x00cc99), rgb(0x00cc66), rgb(0x00cc33), rgb(0x00cc00),
        rgb(0x0099ff), rgb(0x0099cc), rgb(0x009999), rgb(0x009966), rgb(0x009933), rgb(0x009900),
        rgb(0x0066ff), rgb(0x0066cc), rgb(0x006699), rgb(0x006666), rgb(0x006633), rgb(0x006600),
        rgb(0x0033ff), rgb(0x0033cc), rgb(0x003399), rgb(0x003366), rgb(0x003333), rgb(0x003300),
        rgb(0x0000ff), rgb(0x0000cc), rgb(0x000099), rgb(0x000066), rgb(0x000033), rgb(0x000000),
    ] },
    Preset { name: "X11", author: "", names: systems::X11_NAMES, colors: systems::X11 },
    Preset { name: "Solarized", author: "Ethan Schoonover", names: systems::SOLARIZED_NAMES, colors: systems::SOLARIZED },
];
