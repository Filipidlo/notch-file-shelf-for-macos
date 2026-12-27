//! Every text the app shows, in every language it speaks.
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    English,
    Czech,
    Spanish,
}

impl Lang {
    /// To add a language, add it here and a column to the table below.
    pub const ALL: [Lang; 3] = [Lang::English, Lang::Czech, Lang::Spanish];

    pub fn code(self) -> &'static str {
        ["en", "cs", "es"][self as usize]
    }
    /// The language's name in itself.
    pub fn name(self) -> &'static str {
        ["English", "Čeština", "Español"][self as usize]
    }
    /// Understands both "cs" and "cs-CZ".
    pub fn from_code(code: &str) -> Option<Lang> {
        let short = code.split(['-', '_']).next()?;
        Lang::ALL.into_iter().find(|l| l.code().eq_ignore_ascii_case(short))
    }
    pub fn current() -> Lang {
        Lang::ALL[CURRENT.load(Ordering::Relaxed)]
    }
    pub fn make_current(self) {
        CURRENT.store(self as usize, Ordering::Relaxed);
    }
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// The text in the current language.
pub fn t(text: T) -> &'static str {
    TABLE[text as usize][Lang::current() as usize]
}

macro_rules! texts {
    ($($key:ident: $en:literal, $cs:literal, $es:literal;)*) => {
        #[derive(Clone, Copy)]
        pub enum T { $($key),* }
        const TABLE: &[[&str; 3]] = &[$([$en, $cs, $es]),*];
    };
}

texts! {
    Hint: "Take a screenshot, or drop a file here",
        "Pořiďte snímek obrazovky nebo sem přetáhněte soubor",
        "Haz una captura o suelta un archivo aquí";
    HintBlocked: "Can't see your screenshots folder. Right-click here to fix it.",
        "Složka se snímky není přístupná. Opravíte to kliknutím pravým tlačítkem.",
        "No puedo ver tu carpeta de capturas. Haz clic derecho aquí para arreglarlo.";
    Cut: "Cut", "Vyjmout", "Cortar";
    CutDetail: "Removes the original file", "Původní soubor se odstraní", "Elimina el archivo original";
    Copy: "Copy", "Kopírovat", "Copiar";
    CopyDetail: "Keeps the original where it is", "Původní soubor zůstane na místě", "Deja el original en su sitio";
    Open: "Open", "Otevřít", "Abrir";
    ShowInFinder: "Show in Finder", "Zobrazit ve Finderu", "Mostrar en el Finder";
    Remove: "Remove from Shelf", "Odebrat z poličky", "Quitar del estante";
    AllowAccess: "Allow Access to Screenshots…", "Povolit přístup ke snímkům…", "Permitir acceso a las capturas…";
    ShowShelf: "Show Shelf", "Zobrazit poličku", "Mostrar estante";
    TrashAll: "Move All to Trash…", "Přesunout vše do koše…", "Trasladar todo a la papelera…";
    Instant: "Instant Screenshots", "Okamžité snímky", "Capturas instantáneas";
    InstantDetail: "Turns off the macOS preview in the corner, so there is no 5-second wait.",
        "Vypne náhled macOS v rohu obrazovky, takže se nečeká 5 sekund.",
        "Desactiva la vista previa de macOS en la esquina y evita esperar 5 segundos.";
    Login: "Open at Login", "Otevřít při přihlášení", "Abrir al iniciar sesión";
    Settings: "Settings…", "Nastavení…", "Ajustes…";
    ShowLog: "Show Log File", "Zobrazit soubor protokolu", "Mostrar archivo de registro";
    Version: "Version", "Verze", "Versión";
    Quit: "Quit Notch Shelf", "Ukončit Notch Shelf", "Salir de Notch Shelf";
    CloseWindow: "Close Window", "Zavřít okno", "Cerrar ventana";
    TrashAllTitle: "Move everything on the shelf to the Trash?",
        "Přesunout všechno z poličky do koše?",
        "¿Trasladar todo lo del estante a la papelera?";
    TrashAllText: "Screenshots are kept only on the shelf, so this removes them. You can still get them back from the Trash.",
        "Snímky jsou uložené jen na poličce, takže je tím odstraníte. Z koše je ale můžete obnovit.",
        "Las capturas solo se guardan en el estante, así que esto las elimina. Aún podrás recuperarlas de la papelera.";
    MoveToTrash: "Move to Trash", "Přesunout do koše", "Trasladar a la papelera";
    Cancel: "Cancel", "Zrušit", "Cancelar";
    FirstTitle: "Make screenshots fly in instantly?",
        "Mají snímky přilétat okamžitě?",
        "¿Quieres que las capturas lleguen al instante?";
    FirstText: "macOS shows a small preview in the corner and holds each screenshot for about 5 seconds. Turning that preview off lets screenshots go to the shelf right away.\n\nThis changes a macOS setting. You can switch it back any time in Notch Shelf.",
        "macOS ukazuje v rohu malý náhled a každý snímek asi 5 sekund zdrží. Když náhled vypnete, snímky půjdou na poličku hned.\n\nZmění se tím nastavení macOS. V Notch Shelf ho můžete kdykoli vrátit zpět.",
        "macOS muestra una vista previa en la esquina y retiene cada captura unos 5 segundos. Si la desactivas, las capturas irán al estante enseguida.\n\nEsto cambia un ajuste de macOS. Puedes revertirlo cuando quieras en Notch Shelf.";
    PreviewOff: "Turn Off Preview", "Vypnout náhled", "Desactivar vista previa";
    PreviewKeep: "Keep Preview", "Ponechat náhled", "Mantener vista previa";
    LoginFailed: "Couldn't change Open at Login", "Otevírání při přihlášení se nepodařilo změnit", "No se pudo cambiar la apertura al iniciar sesión";
    LoginFailedText: "Make sure Notch Shelf is in your Applications folder.",
        "Zkontrolujte, že je Notch Shelf ve složce Aplikace.",
        "Comprueba que Notch Shelf esté en la carpeta Aplicaciones.";
    FolderFailed: "Notch Shelf can't open its folder", "Notch Shelf nemůže otevřít svou složku", "Notch Shelf no puede abrir su carpeta";
    SettingsTitle: "Notch Shelf Settings", "Nastavení Notch Shelf", "Ajustes de Notch Shelf";
    Language: "Language", "Jazyk", "Idioma";
    Appearance: "Appearance", "Vzhled", "Aspecto";
    Dark: "Dark", "Tmavý", "Oscuro";
    Light: "Light", "Světlý", "Claro";
    Halo: "Halo around the notch", "Záře kolem výřezu", "Halo alrededor del notch";
    HaloDetail: "Pick a color, or use the box on the right for any other.",
        "Vyberte barvu, nebo si vpravo nastavte vlastní.",
        "Elige un color, o usa el cuadro de la derecha para cualquier otro.";
    ShowHalo: "Show the halo", "Zobrazovat záři", "Mostrar el halo";
    HaloAlways: "All the time", "Pořád", "Siempre";
    HaloDesktop: "Only on the desktop", "Jen na ploše", "Solo en el escritorio";
    NoHalo: "No halo", "Bez záře", "Sin halo";
    CustomColor: "Any color", "Vlastní barva", "Cualquier color";
    Purple: "Purple", "Fialová", "Morado";
    Blue: "Blue", "Modrá", "Azul";
    Cyan: "Cyan", "Tyrkysová", "Cian";
    Green: "Green", "Zelená", "Verde";
    Yellow: "Yellow", "Žlutá", "Amarillo";
    Orange: "Orange", "Oranžová", "Naranja";
    Red: "Red", "Červená", "Rojo";
    Pink: "Pink", "Růžová", "Rosa";
    White: "White", "Bílá", "Blanco";
}

pub type Rgb = [f64; 3];

/// Halo colours offered in Settings.
pub const HALOS: [(T, Rgb); 9] = [
    (T::Purple, [0.62, 0.36, 1.0]),
    (T::Blue, [0.2, 0.5, 1.0]),
    (T::Cyan, [0.2, 0.85, 0.95]),
    (T::Green, [0.25, 0.85, 0.45]),
    (T::Yellow, [1.0, 0.82, 0.2]),
    (T::Orange, [1.0, 0.55, 0.15]),
    (T::Red, [1.0, 0.25, 0.3]),
    (T::Pink, [1.0, 0.4, 0.75]),
    (T::White, [1.0, 1.0, 1.0]),
];

/// Colours are saved as "r,g,b"; anything else means no halo.
pub fn rgb_to_text(c: Option<Rgb>) -> String {
    c.map(|[r, g, b]| format!("{r:.4},{g:.4},{b:.4}")).unwrap_or_default()
}
pub fn rgb_from_text(s: &str) -> Option<Rgb> {
    let parts: Vec<f64> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let rgb: Rgb = parts.try_into().ok()?;
    rgb.iter().all(|v| (0.0..=1.0).contains(v)).then_some(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_exists_in_every_language() {
        for row in TABLE {
            assert!(row.iter().all(|s| !s.trim().is_empty()), "{row:?}");
            let dots = row[0].ends_with('…');
            assert!(row.iter().all(|s| s.ends_with('…') == dots), "{row:?}");
        }
    }

    #[test]
    fn languages_by_code() {
        assert_eq!(Lang::from_code("cs-CZ"), Some(Lang::Czech));
        assert_eq!(Lang::from_code("es"), Some(Lang::Spanish));
        assert_eq!(Lang::from_code("de-DE"), None);
        for l in Lang::ALL {
            assert_eq!(Lang::from_code(l.code()), Some(l));
        }
    }

    #[test]
    fn colours_survive_saving() {
        for (_, c) in HALOS {
            assert_eq!(rgb_from_text(&rgb_to_text(Some(c))), Some(c));
        }
        for bad in ["", "1,2", "1,1,9", "a,b,c", "NaN,0,0"] {
            assert_eq!(rgb_from_text(bad), None, "{bad}");
        }
        assert_eq!(rgb_from_text(&rgb_to_text(None)), None);
    }
}
