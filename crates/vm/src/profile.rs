//! Perfiles de API por app: el usuario no cambia nada. Al
//! instalar/abrir una app, el sistema lee minSdk/targetSdk de
//! su manifiesto y la VM la gestiona con el perfil de su
//! generación; al volver a otra app, aplica el suyo. Que no
//! se note: sin interruptor visible.
//!
//! Objetivo de Raúl: soportar apps de todos los Android por
//! etapas. Hoy: Android 2 (Froyo/Gingerbread, API 10) completo
//! como hasta ahora y Android 3 (Honeycomb, API 13) como base
//! diferenciada. Cambiar a Android 3 añade su API (Fragment,
//! ActionBar, animación de propiedades...); volver a Android 2
//! restaura la identidad Froyo. Las clases ya registradas no se
//! borran al volver: una app Android 2 no las usa y quitarlas
//! rompería objetos vivos; lo que cambia es la identidad
//! (Build.VERSION, propiedades) y qué API nueva se ofrece.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiProfile {
    /// Android 2.3.3 Gingerbread, API 10 (tope de la etapa 2.x).
    Android2,
    /// Android 3.2 Honeycomb, API 13 (tope de la etapa 3.x).
    Android3,
    /// Android 4.4.2 KitKat, API 19 (tope de la etapa 4.x: ICS,
    /// Jelly Bean y KitKat; incluye toda la API de Honeycomb).
    Android4,
    /// Android 17 Cinnamon Bun, API 37. Etapa inicial: identidad
    /// y DEX moderno; la API 20-36 sigue sin portar entera.
    Android17,
}

impl ApiProfile {
    pub fn sdk_int(self) -> i32 {
        match self {
            ApiProfile::Android2 => 10,
            ApiProfile::Android3 => 13,
            ApiProfile::Android4 => 19,
            ApiProfile::Android17 => 37,
        }
    }
    pub fn release(self) -> &'static str {
        match self {
            ApiProfile::Android2 => "2.3.3",
            ApiProfile::Android3 => "3.2",
            ApiProfile::Android4 => "4.4.2",
            ApiProfile::Android17 => "17",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ApiProfile::Android2 => "Android 2",
            ApiProfile::Android3 => "Android 3",
            ApiProfile::Android4 => "Android 4",
            ApiProfile::Android17 => "Android 17",
        }
    }
    pub fn parse(s: &str) -> Option<ApiProfile> {
        match s.trim().to_ascii_lowercase().as_str() {
            "2" | "android2" | "android-2" | "froyo" | "gingerbread" => {
                Some(ApiProfile::Android2)
            }
            "3" | "android3" | "android-3" | "honeycomb" => Some(ApiProfile::Android3),
            "4" | "android4" | "android-4" | "ics" | "jellybean" | "kitkat" => Some(ApiProfile::Android4),
            "17" | "android17" | "android-17" | "cinnamon" | "cinnamon-bun" => Some(ApiProfile::Android17),
            _ => None,
        }
    }
    pub fn other(self) -> ApiProfile {
        match self {
            ApiProfile::Android2 => ApiProfile::Android3,
            ApiProfile::Android3 => ApiProfile::Android4,
            ApiProfile::Android4 => ApiProfile::Android17,
            ApiProfile::Android17 => ApiProfile::Android2,
        }
    }
    /// API mínima que este perfil ofrece a las apps: una app con
    /// minSdk mayor que esto no debería instalarse en el perfil.
    pub fn supports_min_sdk(self, min_sdk: i32) -> bool {
        min_sdk <= self.sdk_int()
    }
    /// Perfil automático de una app según su manifiesto, sin
    /// que el usuario toque nada: si necesita o apunta a
    /// Honeycomb (minSdk o targetSdk >= 11) va con Android 3;
    /// si es de la época 2.x (o no declara nada) va con
    /// Android 2, identidad Froyo intacta. Una app con minSdk
    /// mayor que 13 recibe Android 3 como mejor esfuerzo de
    /// esta etapa. minSdk/targetSdk >= 14 (ICS..KitKat) va con
    /// Android 4.
    pub fn for_app(min_sdk: Option<i32>, target_sdk: Option<i32>) -> ApiProfile {
        let wants = |level: i32| {
            min_sdk.map(|m| m >= level).unwrap_or(false)
                || target_sdk.map(|t| t >= level).unwrap_or(false)
        };
        // minSdk above KitKat (API 19) cannot be met by the Android 4
        // profile: such apps (e.g. minSdk 23) get the modern one.
        if wants(37) || min_sdk.is_some_and(|m| m > 19) {
            ApiProfile::Android17
        } else if wants(14) {
            ApiProfile::Android4
        } else if wants(11) {
            ApiProfile::Android3
        } else {
            ApiProfile::Android2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_distinct_and_parse() {
        assert_eq!(ApiProfile::Android2.sdk_int(), 10);
        assert_eq!(ApiProfile::Android3.sdk_int(), 13);
        assert_eq!(ApiProfile::parse("honeycomb"), Some(ApiProfile::Android3));
        assert_eq!(ApiProfile::parse("2"), Some(ApiProfile::Android2));
        assert_eq!(ApiProfile::parse("4"), Some(ApiProfile::Android4));
        assert_eq!(ApiProfile::parse("5"), None);
        assert_eq!(ApiProfile::parse("17"), Some(ApiProfile::Android17));
        assert_eq!(ApiProfile::Android17.sdk_int(), 37);
        assert!(ApiProfile::Android17.supports_min_sdk(37));
        assert_eq!(ApiProfile::Android4.sdk_int(), 19);
        assert!(ApiProfile::Android4.supports_min_sdk(19));
        assert!(ApiProfile::Android3.supports_min_sdk(11));
        assert!(!ApiProfile::Android2.supports_min_sdk(11));
        assert!(ApiProfile::Android2.supports_min_sdk(8));
    }

    #[test]
    fn profile_is_automatic_from_manifest_sdk() {
        // Época Froyo/Gingerbread: Android 2, como siempre.
        assert_eq!(ApiProfile::for_app(Some(8), Some(10)), ApiProfile::Android2);
        assert_eq!(ApiProfile::for_app(Some(7), None), ApiProfile::Android2);
        assert_eq!(ApiProfile::for_app(None, None), ApiProfile::Android2);
        // Necesita Honeycomb o apunta a él: Android 3 solo.
        assert_eq!(ApiProfile::for_app(Some(11), Some(13)), ApiProfile::Android3);
        assert_eq!(ApiProfile::for_app(Some(8), Some(13)), ApiProfile::Android3);
        assert_eq!(ApiProfile::for_app(Some(12), None), ApiProfile::Android3);
        // ICS..KitKat: Android 4.
        assert_eq!(ApiProfile::for_app(Some(14), Some(18)), ApiProfile::Android4);
        assert_eq!(ApiProfile::for_app(Some(11), Some(16)), ApiProfile::Android4);
        assert_eq!(ApiProfile::for_app(Some(8), Some(19)), ApiProfile::Android4);
        assert_eq!(ApiProfile::for_app(Some(37), Some(37)), ApiProfile::Android17);
        assert_eq!(ApiProfile::for_app(Some(24), Some(37)), ApiProfile::Android17);
    }
}
