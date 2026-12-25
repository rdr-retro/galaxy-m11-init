//! Salida de sonido que ven las apps de Android 17: una sesión del sistema con
//! una sola ruta, el altavoz del aparato.
use super::*;

const ROUTER: &str = "Landroid/media/MediaRouter2;";
const CONTROLLER: &str = "Landroid/media/MediaRouter2$RoutingController;";
const SESSION: &str = "Landroid/media/RoutingSessionInfo;";
const ROUTE: &str = "Landroid/media/MediaRoute2Info;";
const ROUTE_ID: &str = "DEVICE_ROUTE";
/// AudioManager.STREAM_MUSIC y su máximo.
const MUSIC: i32 = 3;
const MAX: i32 = 15;

impl Vm {
    pub(crate) fn media17_call(&mut self, declaring: &str, sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        let int = |v: i32| Some(Ok(Outcome::ReturnInt(v)));
        match (declaring, name) {
            (ROUTER, "getControllers") => Some(self.one_of(CONTROLLER)),
            (ROUTER, "getSystemController") => Some(self.alloc_object(CONTROLLER).map(Outcome::ReturnObject)),
            (ROUTER, "getRoutes") | (CONTROLLER, "getSelectedRoutes") => Some(self.one_of(ROUTE)),
            (CONTROLLER, "getRoutingSessionInfo") => Some(self.alloc_object(SESSION).map(Outcome::ReturnObject)),
            (SESSION, "getSelectedRoutes") => {
                let id = self.alloc_string(ROUTE_ID);
                Some(self.new_list(&[id]).map(Outcome::ReturnObject))
            }
            (SESSION, "isSystemSession") | (ROUTE, "isSystemRoute") => int(1),
            (SESSION | CONTROLLER, "getId") => Some(Ok(Outcome::ReturnObject(self.alloc_string("SYSTEM_SESSION")))),
            (ROUTE, "getId" | "getOriginalId") => Some(Ok(Outcome::ReturnObject(self.alloc_string(ROUTE_ID)))),
            (ROUTE, "getName") => Some(Ok(Outcome::ReturnObject(self.alloc_string("Phone")))),
            // TYPE_BUILTIN_SPEAKER; CONNECTION_STATE_CONNECTED; PLAYBACK_VOLUME_VARIABLE.
            (ROUTE, "getType") | (ROUTE, "getConnectionState") => int(2),
            (SESSION | ROUTE | CONTROLLER, "getVolumeHandling") => int(1),
            (SESSION | ROUTE | CONTROLLER, "getVolumeMax") => int(MAX),
            (SESSION | ROUTE | CONTROLLER, "getVolume") => int(self.services.audio_volumes.get(&MUSIC).copied().unwrap_or(7)),
            (ROUTE, "getDeduplicationIds") if sig.ends_with("Ljava/util/Set;") =>
                Some(self.call_static_sig("Ljava/util/Collections;", "emptySet", "()Ljava/util/Set;", &[])),
            _ => None,
        }
    }

    fn one_of(&mut self, class: &str) -> Result<Outcome, VmError> {
        let one = self.alloc_object(class)?;
        self.local_roots.push(one);
        let list = self.new_list(&[one]);
        self.local_roots.pop();
        list.map(Outcome::ReturnObject)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_altavoz_sigue_al_volumen_de_la_musica() {
        let mut vm = Vm::empty();
        vm.services.audio_volumes.insert(MUSIC, 11);
        assert!(matches!(vm.media17_call(ROUTE, "()I", "getVolume"), Some(Ok(Outcome::ReturnInt(11)))));
        assert!(matches!(vm.media17_call(ROUTE, "()I", "getType"), Some(Ok(Outcome::ReturnInt(2)))));
        assert!(vm.media17_call("Landroid/media/Ringtone;", "()I", "getVolume").is_none());
    }
}
