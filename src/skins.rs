// Colour skins, each from an open-source colour theme (MIT; credits below).
// Values: chrome, canvas, app, raised, text, muted, faint, accent fill, accent text, text on accent, danger.
#[derive(Clone, Copy)]
pub struct SkinColors {
    pub c: [u32; 11],
    pub line: Option<u32>,
}

pub struct SkinDef {
    pub id: &'static str,
    pub name: &'static str,
    pub credit: &'static str,
    pub dark: Option<SkinColors>,
    pub light: Option<SkinColors>,
}

pub const SKINS: &[SkinDef] = &[
    SkinDef { id: "ayu", name: "Ayu", credit: "Ayu by Ike Kurghinyan (MIT)", dark: Some(SkinColors { c: [0x1f2430, 0x242936, 0x242936, 0x282e3b, 0xcccac2, 0x8d95a3, 0x6d778e, 0xffcc66, 0xffcc66, 0x6f5622, 0xff6666], line: Some(0x171b24) }), light: Some(SkinColors { c: [0xf8f9fa, 0xfcfcfc, 0xfcfcfc, 0xfafafa, 0x5c6166, 0x677485, 0x848f9f, 0xf29718, 0xa56409, 0x5b3601, 0xde2020], line: None }) },
    SkinDef { id: "catppuccin", name: "Catppuccin", credit: "Catppuccin by Catppuccin (MIT)", dark: Some(SkinColors { c: [0x181825, 0x1e1e2e, 0x1e1e2e, 0x181825, 0xcdd6f4, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0x89b4fa, 0x11111b, 0xf38ba8], line: Some(0x585b70) }), light: Some(SkinColors { c: [0xe6e9ef, 0xeff1f5, 0xeff1f5, 0xe6e9ef, 0x4c4f69, 0x4c4f69, 0x6c6f85, 0x8839ef, 0x0b59f4, 0xe8ebf0, 0xcd0f38], line: Some(0xacb0be) }) },
    SkinDef { id: "dracula", name: "Dracula", credit: "Dracula by Dracula Theme (MIT)", dark: Some(SkinColors { c: [0x21222c, 0x282a36, 0x282a36, 0x21222c, 0xf8f8f2, 0xbababa, 0x6272a4, 0x44475a, 0x8692b9, 0xf8f8f2, 0xff5555], line: Some(0xbd93f9) }), light: None },
    SkinDef { id: "everforest", name: "Everforest", credit: "Everforest by sainnhe (MIT)", dark: Some(SkinColors { c: [0x2d353b, 0x2d353b, 0x2d353b, 0x2d353b, 0xd3c6aa, 0x95a099, 0x76827b, 0xa7c080, 0xa7c080, 0x2d353b, 0xe67e80], line: Some(0x2d353b) }), light: Some(SkinColors { c: [0xfdf6e3, 0xfdf6e3, 0xfdf6e3, 0xfdf6e3, 0x5c6a72, 0x677465, 0x8a9070, 0x93b259, 0x697801, 0x4d3a05, 0xe00d09], line: Some(0xfdf6e3) }) },
    SkinDef { id: "github", name: "GitHub", credit: "GitHub by Primer (MIT)", dark: Some(SkinColors { c: [0x010409, 0x0d1117, 0x0d1117, 0x161b22, 0xe6edf3, 0x7d8590, 0x6e7681, 0x238636, 0x2f81f7, 0xffffff, 0xf85149], line: Some(0x30363d) }), light: Some(SkinColors { c: [0xf6f8fa, 0xffffff, 0xffffff, 0xffffff, 0x1f2328, 0x656d76, 0x86909a, 0x1f883d, 0x0969da, 0xffffff, 0xcf222e], line: Some(0xd0d7de) }) },
    SkinDef { id: "gruvbox", name: "Gruvbox", credit: "Gruvbox by JD (MIT)", dark: Some(SkinColors { c: [0x282828, 0x282828, 0x282828, 0x282828, 0xebdbb2, 0xb1a589, 0x7c7066, 0x375758, 0x83a598, 0xebdbb2, 0xfb5643], line: Some(0x3c3836) }), light: Some(SkinColors { c: [0xfbf1c7, 0xfbf1c7, 0xfbf1c7, 0xfbf1c7, 0x3c3836, 0x726d60, 0x9e8860, 0xa0bba7, 0x076678, 0x3c3836, 0x9d0006], line: Some(0xebdbb2) }) },
    SkinDef { id: "minimal", name: "Minimal", credit: "Minimal by Steph Ango (kepano) (MIT)", dark: Some(SkinColors { c: [0x212121, 0x262626, 0x262626, 0x212121, 0xd1d1d1, 0x999999, 0x707070, 0x7992a0, 0x889eaa, 0x262626, 0xda6b7a], line: Some(0x363636) }), light: Some(SkinColors { c: [0xf5f5f5, 0xffffff, 0xffffff, 0xf5f5f5, 0x0f0f0f, 0x707070, 0x8c8c8c, 0x7c95a2, 0x5b7380, 0x2b2b2b, 0xcd364a], line: Some(0xe6e6e6) }) },
    SkinDef { id: "night-owl", name: "Night Owl", credit: "Night Owl by Sarah Drasner (MIT)", dark: Some(SkinColors { c: [0x011627, 0x011627, 0x011627, 0x021320, 0xd6deeb, 0x96a2b0, 0x4d677c, 0x654aa3, 0x3584c2, 0xe0dbed, 0xef5350], line: Some(0x5f7e97) }), light: Some(SkinColors { c: [0xf0f0f0, 0xfbfbfb, 0xfbfbfb, 0xf0f0f0, 0x403f53, 0x403f53, 0x728f9d, 0x2aa298, 0x606e6e, 0x292929, 0x403f53], line: Some(0xd9d9d9) }) },
    SkinDef { id: "nord", name: "Nord", credit: "Nord by Arctic Ice Studio (MIT)", dark: Some(SkinColors { c: [0x2e3440, 0x2e3440, 0x2e3440, 0x2e3440, 0xd8dee9, 0xc7cdd8, 0x818da5, 0x82b7c6, 0x88c0d0, 0x2e3440, 0xd89fa4], line: Some(0x3b4252) }), light: None },
    SkinDef { id: "one-dark-pro", name: "One Dark Pro", credit: "One Dark Pro by Binaryify (MIT)", dark: Some(SkinColors { c: [0x21252b, 0x282c34, 0x282c34, 0x21252b, 0xabb2bf, 0xabb2bf, 0x6a758e, 0x404754, 0x61afef, 0xffffff, 0xd77a75], line: Some(0x3e4452) }), light: None },
    SkinDef { id: "rose-pine", name: "Rosé Pine", credit: "Rosé Pine by Rosé Pine (MIT)", dark: Some(SkinColors { c: [0x191724, 0x191724, 0x191724, 0x1f1d2e, 0xe0def4, 0x908caa, 0x908caa, 0xebbcba, 0xc4a7e7, 0x191724, 0xeb6f92], line: None }), light: Some(SkinColors { c: [0xfaf4ed, 0xfaf4ed, 0xfaf4ed, 0xfffaf3, 0x575279, 0x716d8c, 0x797593, 0xd7827e, 0x7e649b, 0x422c12, 0xab526c], line: None }) },
    SkinDef { id: "solarized", name: "Solarized", credit: "Solarized by Microsoft Corporation (palette by Ethan Schoonover) (MIT)", dark: Some(SkinColors { c: [0x00212b, 0x002b36, 0x002b36, 0x00212b, 0x99a7a9, 0x93a9ad, 0x638a93, 0x197271, 0x28b5b3, 0xffffff, 0xffeaea], line: Some(0x2b2b4a) }), light: Some(SkinColors { c: [0xeee8d5, 0xfdf6e3, 0xfdf6e3, 0xeee8d5, 0x445258, 0x485252, 0x636e69, 0xac9d57, 0x624c34, 0x000000, 0x982925], line: Some(0xddd6c1) }) },
    SkinDef { id: "tokyo-night", name: "Tokyo Night", credit: "Tokyo Night by Enkia (MIT)", dark: Some(SkinColors { c: [0x16161e, 0x1a1b26, 0x1a1b26, 0x16161e, 0xa9b1d6, 0x7c82a0, 0x5e678d, 0x385191, 0x6586bd, 0xffffff, 0x7c82a0], line: Some(0x101014) }), light: Some(SkinColors { c: [0xd6d8df, 0xe6e7ed, 0xe6e7ed, 0xd6d8df, 0x343b59, 0x5b5c68, 0x707280, 0x426cb3, 0x2959aa, 0xffffff, 0x565b77], line: Some(0xc1c2c7) }) },
];
