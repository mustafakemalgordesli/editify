//! Fonts bundled with Editify (all SIL Open Font License; see LICENSES/).
//! Every one covers Turkish letters (tested below).

use ab_glyph::{FontRef, VariableFont};
use serde::{Deserialize, Serialize};

use crate::i18n::l;

static MONTSERRAT: &[u8] = include_bytes!("../assets/fonts/Montserrat-ExtraBold.ttf");
static BEBAS: &[u8] = include_bytes!("../assets/fonts/BebasNeue-Regular.ttf");
static ANTON: &[u8] = include_bytes!("../assets/fonts/Anton-Regular.ttf");
static OSWALD: &[u8] = include_bytes!("../assets/fonts/Oswald-Variable.ttf");
static PLAYFAIR: &[u8] = include_bytes!("../assets/fonts/PlayfairDisplay-Variable.ttf");
static PACIFICO: &[u8] = include_bytes!("../assets/fonts/Pacifico-Regular.ttf");
static CAVEAT: &[u8] = include_bytes!("../assets/fonts/Caveat-Variable.ttf");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FontChoice {
    #[default]
    Montserrat,
    BebasNeue,
    Anton,
    Oswald,
    Playfair,
    Pacifico,
    Caveat,
}

impl FontChoice {
    pub const ALL: [FontChoice; 7] = [
        Self::Montserrat,
        Self::BebasNeue,
        Self::Anton,
        Self::Oswald,
        Self::Playfair,
        Self::Pacifico,
        Self::Caveat,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Montserrat => l("Montserrat (kalın)", "Montserrat (bold)"),
            Self::BebasNeue => l("Bebas Neue (başlık)", "Bebas Neue (display)"),
            Self::Anton => l("Anton (dar, kalın)", "Anton (condensed bold)"),
            Self::Oswald => l("Oswald (dar)", "Oswald (condensed)"),
            Self::Playfair => l("Playfair (serif)", "Playfair (serif)"),
            Self::Pacifico => l("Pacifico (el yazısı)", "Pacifico (script)"),
            Self::Caveat => l("Caveat (el yazısı)", "Caveat (handwriting)"),
        }
    }

    /// The font, with variable fonts set to a bold weight.
    pub fn font(self) -> FontRef<'static> {
        let (data, weight) = match self {
            Self::Montserrat => (MONTSERRAT, None),
            Self::BebasNeue => (BEBAS, None),
            Self::Anton => (ANTON, None),
            Self::Oswald => (OSWALD, Some(600.0)),
            Self::Playfair => (PLAYFAIR, Some(700.0)),
            Self::Pacifico => (PACIFICO, None),
            Self::Caveat => (CAVEAT, Some(700.0)),
        };
        let mut f = FontRef::try_from_slice(data).expect("bundled font is valid");
        if let Some(w) = weight {
            f.set_variation(b"wght", w);
        }
        f
    }

    /// Script fonts look wrong in capitals.
    pub fn suits_uppercase(self) -> bool {
        !matches!(self, Self::Pacifico | Self::Caveat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ab_glyph::Font;

    #[test]
    fn every_font_covers_turkish_letters() {
        for f in FontChoice::ALL {
            let font = f.font();
            for c in "ğĞüÜşŞıİöÖçÇ0123456789ABCabc!?".chars() {
                assert_ne!(font.glyph_id(c).0, 0, "{f:?} has no glyph for {c:?}");
            }
        }
    }

    #[test]
    fn variable_fonts_take_the_bold_weight() {
        for f in [FontChoice::Oswald, FontChoice::Playfair, FontChoice::Caveat] {
            let mut font = f.font();
            assert!(
                font.set_variation(b"wght", 700.0),
                "{f:?} has a weight axis"
            );
        }
    }
}
