//! Red como la ve una app moderna: Network, NetworkCapabilities,
//! LinkProperties, NetworkRequest y los NetworkCallback de
//! ConnectivityManager, a partir de las rutas reales del equipo.

use super::*;
use std::time::{Duration, Instant};

const CM: &str = "Landroid/net/ConnectivityManager;";
const NET: &str = "Landroid/net/Network;";
const CAPS: &str = "Landroid/net/NetworkCapabilities;";
const LINK: &str = "Landroid/net/LinkProperties;";
const REQ: &str = "Landroid/net/NetworkRequest;";
const BUILDER: &str = "Landroid/net/NetworkRequest$Builder;";
const CB: &str = "Landroid/net/ConnectivityManager$NetworkCallback;";
/// Runnable interno que entrega un aviso en el Looper del Handler.
const EVENT: &str = "Landroid/net/ConnectivityManager$CallbackHandler;";

/// Los 32 bits bajos de todo network handle (android/net/Network.java).
const HANDLE_MAGIC: i64 = 0xcafe_d00d;
const WIFI: u32 = 1;
const ETHERNET: u32 = 3;

const AVAILABLE: u32 = 0;
const LOST: u32 = 1;
const UNAVAILABLE: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Link {
    iface: String,
    transport: u32,
    mtu: u32,
}

#[derive(Debug, Clone)]
struct NetWatch {
    callback: u32,
    handler: u32,
    caps: u64,
    transports: u64,
    /// Red avisada con onAvailable y aún no perdida.
    told: u32,
    /// Plazo de requestNetwork(…, timeoutMs).
    until: Option<Instant>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct NetState {
    link: Option<Link>,
    /// Objeto Network de la conexión actual.
    network: u32,
    last_id: u32,
    checked: Option<Instant>,
    watches: Vec<NetWatch>,
}

impl NetState {
    pub(crate) fn roots(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.network)
            .chain(self.watches.iter().flat_map(|w| [w.callback, w.handler, w.told]))
    }
}

/// Interfaz de la ruta por defecto con menor métrica.
fn default_iface(v4: &str, v6: &str) -> Option<String> {
    let four = v4.lines().skip(1).filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 7 && f[1] == "00000000" && f[7] == "00000000")
            .then(|| (f[6].parse::<u32>().unwrap_or(u32::MAX), f[0].to_string()))
    });
    let six = v6.lines().filter_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 9 && f[1] == "00" && f[0].bytes().all(|b| b == b'0'))
            .then(|| (u32::from_str_radix(f[5], 16).unwrap_or(u32::MAX), f[9].to_string()))
    });
    four.min().or_else(|| six.filter(|(_, i)| i != "lo").min()).map(|(_, i)| i)
}

fn current_link() -> Option<Link> {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let iface = default_iface(&read("/proc/net/route"), &read("/proc/net/ipv6_route"))?;
    let sys = format!("/sys/class/net/{iface}");
    let wireless = ["wireless", "phy80211"].iter().any(|d| std::path::Path::new(&format!("{sys}/{d}")).exists());
    Some(Link {
        transport: if wireless { WIFI } else { ETHERNET },
        mtu: read(&format!("{sys}/mtu")).trim().parse().unwrap_or(0),
        iface,
    })
}

/// Lo que cumple una red doméstica normal: sin medir, con internet, sin
/// restricciones, de confianza, sin VPN, validada, sin itinerancia, en
/// primer plano, sin congestión, activa, sin VCN y sin límite de ancho.
fn link_caps() -> u64 {
    [11u32, 12, 13, 14, 15, 16, 18, 19, 20, 21, 28, 37].iter().fold(0, |m, c| m | 1 << c)
}

/// Capacidades que NetworkRequest.Builder pide de entrada.
fn default_request_caps() -> u64 {
    1 << 13 | 1 << 14 | 1 << 15
}

impl Vm {
    pub(crate) fn register_netmon(&mut self) {
        use crate::android::{cls, nm};
        let handler = "Landroid/os/Handler;";
        let sets: Vec<(&str, &str, Vec<(&str, String)>)> = vec![
            (CM, "Ljava/lang/Object;", vec![
                ("getActiveNetwork", format!("(){NET}")),
                ("getAllNetworks", format!("()[{NET}")),
                ("getBoundNetworkForProcess", format!("(){NET}")),
                ("bindProcessToNetwork", format!("({NET})Z")),
                ("getNetworkCapabilities", format!("({NET}){CAPS}")),
                ("getLinkProperties", format!("({NET}){LINK}")),
                ("getNetworkInfo", format!("({NET})Landroid/net/NetworkInfo;")),
                ("isActiveNetworkMetered", "()Z".into()),
                ("isDefaultNetworkActive", "()Z".into()),
                ("getRestrictBackgroundStatus", "()I".into()),
                ("getDefaultProxy", "()Landroid/net/ProxyInfo;".into()),
                ("reportNetworkConnectivity", format!("({NET}Z)V")),
                ("registerDefaultNetworkCallback", format!("({CB})V")),
                ("registerDefaultNetworkCallback", format!("({CB}{handler})V")),
                ("registerNetworkCallback", format!("({REQ}{CB})V")),
                ("registerNetworkCallback", format!("({REQ}{CB}{handler})V")),
                ("registerBestMatchingNetworkCallback", format!("({REQ}{CB}{handler})V")),
                ("requestNetwork", format!("({REQ}{CB})V")),
                ("requestNetwork", format!("({REQ}{CB}I)V")),
                ("requestNetwork", format!("({REQ}{CB}{handler})V")),
                ("requestNetwork", format!("({REQ}{CB}{handler}I)V")),
                ("unregisterNetworkCallback", format!("({CB})V")),
            ]),
            (CB, "Ljava/lang/Object;", vec![
                ("<init>", "()V".into()), ("<init>", "(I)V".into()),
                ("onAvailable", format!("({NET})V")), ("onLosing", format!("({NET}I)V")),
                ("onLost", format!("({NET})V")), ("onUnavailable", "()V".into()),
                ("onCapabilitiesChanged", format!("({NET}{CAPS})V")),
                ("onLinkPropertiesChanged", format!("({NET}{LINK})V")),
                ("onBlockedStatusChanged", format!("({NET}Z)V")),
            ]),
            (EVENT, "Ljava/lang/Object;", vec![("run", "()V".into())]),
            (NET, "Ljava/lang/Object;", vec![
                ("getNetworkHandle", "()J".into()), ("fromNetworkHandle", format!("(J){NET}")),
                ("equals", "(Ljava/lang/Object;)Z".into()), ("hashCode", "()I".into()),
                ("toString", "()Ljava/lang/String;".into()),
                ("openConnection", "(Ljava/net/URL;)Ljava/net/URLConnection;".into()),
                ("getByName", "(Ljava/lang/String;)Ljava/net/InetAddress;".into()),
                ("getAllByName", "(Ljava/lang/String;)[Ljava/net/InetAddress;".into()),
                ("getSocketFactory", "()Ljavax/net/SocketFactory;".into()),
                ("bindSocket", "(Ljava/net/Socket;)V".into()),
                ("bindSocket", "(Ljava/net/DatagramSocket;)V".into()),
            ]),
            (CAPS, "Ljava/lang/Object;", vec![
                ("hasCapability", "(I)Z".into()), ("hasTransport", "(I)Z".into()),
                ("getLinkDownstreamBandwidthKbps", "()I".into()), ("getLinkUpstreamBandwidthKbps", "()I".into()),
                ("getSignalStrength", "()I".into()),
                ("getTransportInfo", "()Landroid/net/TransportInfo;".into()),
            ]),
            (LINK, "Ljava/lang/Object;", vec![
                ("getInterfaceName", "()Ljava/lang/String;".into()), ("getMtu", "()I".into()),
                ("getDnsServers", "()Ljava/util/List;".into()), ("getLinkAddresses", "()Ljava/util/List;".into()),
                ("getRoutes", "()Ljava/util/List;".into()), ("getDomains", "()Ljava/lang/String;".into()),
                ("getHttpProxy", "()Landroid/net/ProxyInfo;".into()),
                ("isPrivateDnsActive", "()Z".into()), ("getPrivateDnsServerName", "()Ljava/lang/String;".into()),
            ]),
            (REQ, "Ljava/lang/Object;", vec![
                ("hasCapability", "(I)Z".into()), ("hasTransport", "(I)Z".into()),
                ("canBeSatisfiedBy", format!("({CAPS})Z")),
            ]),
            (BUILDER, "Ljava/lang/Object;", vec![
                ("<init>", "()V".into()), ("<init>", format!("({REQ})V")), ("build", format!("(){REQ}")),
                ("addCapability", format!("(I){BUILDER}")), ("removeCapability", format!("(I){BUILDER}")),
                ("clearCapabilities", format!("(){BUILDER}")),
                ("addTransportType", format!("(I){BUILDER}")), ("removeTransportType", format!("(I){BUILDER}")),
                ("setNetworkSpecifier", format!("(Landroid/net/NetworkSpecifier;){BUILDER}")),
                ("setNetworkSpecifier", format!("(Ljava/lang/String;){BUILDER}")),
                ("setIncludeOtherUidNetworks", format!("(Z){BUILDER}")),
            ]),
        ];
        for (desc, sup, methods) in sets {
            let info = self.classes.entry(desc.into()).or_insert_with(|| cls(desc, Some(sup), vec![], vec![]));
            for (n, s) in methods {
                info.methods.retain(|m| !(m.name == n && m.signature == s));
                let mut m = nm(n, &s);
                if n == "fromNetworkHandle" {
                    m.access_flags = 0x0009;
                }
                info.methods.push(m);
            }
        }
    }

    /// Relee la red del equipo (como mucho una vez por segundo).
    fn net_refresh(&mut self) -> Result<(), VmError> {
        let net = &self.services.net;
        if net.checked.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return Ok(());
        }
        let link = current_link();
        let net = &mut self.services.net;
        net.checked = Some(Instant::now());
        if link == net.link {
            return Ok(());
        }
        // Otra interfaz es otra red, con otro netId.
        net.link = link;
        net.network = 0;
        if net.link.is_some() {
            net.last_id = net.last_id.max(99) + 1;
            let id = net.last_id;
            let h = self.alloc_object(NET)?;
            self.set_obj_field(h, NET, "netId", "I", id);
            self.services.net.network = h;
        }
        Ok(())
    }

    /// Avisa de los cambios a los NetworkCallback registrados.
    pub(crate) fn net_tick(&mut self) {
        if self.services.net.watches.is_empty() || self.net_refresh().is_err() {
            return;
        }
        let now = self.services.net.network;
        let transport = self.services.net.link.as_ref().map(|l| l.transport).unwrap_or(0);
        for i in 0..self.services.net.watches.len() {
            let w = self.services.net.watches[i].clone();
            let fits = now != 0
                && w.caps & !link_caps() == 0
                && (w.transports == 0 || w.transports & (1 << transport) != 0);
            let target = if fits { now } else { 0 };
            if target == w.told {
                if target == 0 && w.until.is_some_and(|t| Instant::now() >= t) {
                    self.services.net.watches[i].until = None;
                    self.net_post(&w, UNAVAILABLE, 0);
                }
                continue;
            }
            self.services.net.watches[i].told = target;
            if w.told != 0 {
                self.net_post(&w, LOST, w.told);
            }
            if target != 0 {
                self.services.net.watches[i].until = None;
                self.net_post(&w, AVAILABLE, target);
            }
        }
    }

    fn net_post(&mut self, w: &NetWatch, kind: u32, network: u32) {
        let Ok(e) = self.alloc_object(EVENT) else { return };
        self.set_obj_field(e, EVENT, "callback", CB, w.callback);
        self.set_obj_field(e, EVENT, "network", NET, network);
        self.set_obj_field(e, EVENT, "kind", "I", kind);
        self.post_message((Instant::now(), w.handler, 0, e));
    }

    fn net_deliver(&mut self, event: u32) -> Result<Outcome, VmError> {
        let cb = self.obj_field(event, EVENT, "callback", CB);
        let network = self.obj_field(event, EVENT, "network", NET);
        let kind = self.obj_field(event, EVENT, "kind", "I");
        // Dado de baja entre el envío y la entrega.
        if !self.services.net.watches.iter().any(|w| w.callback == cb) {
            return Ok(Outcome::ReturnVoid);
        }
        match kind {
            LOST => return self.call_instance(cb, "onLost", &format!("({NET})V"), &[cb, network]),
            UNAVAILABLE => {
                self.services.net.watches.retain(|w| w.callback != cb);
                return self.call_instance(cb, "onUnavailable", "()V", &[cb]);
            }
            _ => {}
        }
        let saved = self.extra_gc_roots.len();
        self.extra_gc_roots.extend([event, cb, network]);
        let result = (|| {
            self.call_instance(cb, "onAvailable", &format!("({NET})V"), &[cb, network])?;
            let caps = self.net_caps()?;
            self.call_instance(cb, "onCapabilitiesChanged", &format!("({NET}{CAPS})V"), &[cb, network, caps])?;
            let link = self.net_link()?;
            self.call_instance(cb, "onLinkPropertiesChanged", &format!("({NET}{LINK})V"), &[cb, network, link])?;
            self.call_instance(cb, "onBlockedStatusChanged", &format!("({NET}Z)V"), &[cb, network, 0])
        })();
        self.extra_gc_roots.truncate(saved);
        result
    }

    fn net_caps(&mut self) -> Result<u32, VmError> {
        let transport = self.services.net.link.as_ref().map(|l| l.transport).unwrap_or(WIFI);
        let h = self.alloc_object(CAPS)?;
        self.net_set_bits(h, "caps", link_caps());
        self.net_set_bits(h, "transports", 1 << transport);
        Ok(h)
    }

    fn net_link(&mut self) -> Result<u32, VmError> {
        let (iface, mtu) = self.services.net.link.as_ref().map(|l| (l.iface.clone(), l.mtu)).unwrap_or_default();
        let h = self.alloc_object(LINK)?;
        self.set_obj_field(h, LINK, "mtu", "I", mtu);
        let name = self.alloc_string(&iface);
        self.set_obj_field(h, LINK, "iface", "Ljava/lang/String;", name);
        Ok(h)
    }

    fn net_bits(&self, h: u32, what: &str) -> u64 {
        let half = |s: &str| self.obj_field(h, CAPS, &format!("{what}{s}"), "I") as u64;
        half("Lo") | half("Hi") << 32
    }

    fn net_set_bits(&mut self, h: u32, what: &str, bits: u64) {
        self.set_obj_field(h, CAPS, &format!("{what}Lo"), "I", bits as u32);
        self.set_obj_field(h, CAPS, &format!("{what}Hi"), "I", (bits >> 32) as u32);
    }

    fn net_watch(&mut self, args: &[u32], sig: &str, name: &str) -> Result<Outcome, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let by_default = name == "registerDefaultNetworkCallback";
        let (request, callback, rest) = if by_default { (0, a(1), 2) } else { (a(1), a(2), 3) };
        if callback == 0 || (!by_default && request == 0) {
            return Err(VmError::NullPointer { pc: 0 });
        }
        if self.services.net.watches.iter().any(|w| w.callback == callback) {
            return Err(VmError::IllegalArgument("NetworkCallback was already registered".into()));
        }
        let handler = if sig.contains("Landroid/os/Handler;") { a(rest) } else { 0 };
        let until = sig.ends_with("I)V").then(|| Instant::now() + Duration::from_millis(args.last().copied().unwrap_or(0) as u64));
        let (caps, transports) = if by_default { (0, 0) } else { (self.net_bits(request, "caps"), self.net_bits(request, "transports")) };
        self.services.net.watches.push(NetWatch { callback, handler, caps, transports, told: 0, until });
        self.net_tick();
        Ok(Outcome::ReturnVoid)
    }

    pub(crate) fn net_call(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Option<Result<Outcome, VmError>> {
        if ![CM, NET, CAPS, LINK, REQ, BUILDER, CB, EVENT].contains(&declaring) {
            return None;
        }
        let known = self.classes.get(declaring)?.methods.iter().any(|m| m.name == name && m.signature == sig);
        known.then(|| self.net_dispatch(declaring, args, sig, name)).and_then(|r| match r {
            Ok(Some(o)) => Some(Ok(o)),
            Ok(None) => None,
            Err(e) => Some(Err(e)),
        })
    }

    fn net_dispatch(&mut self, declaring: &str, args: &[u32], sig: &str, name: &str) -> Result<Option<Outcome>, VmError> {
        let a = |i: usize| args.get(i).copied().unwrap_or(0);
        let recv = a(0);
        let int = |v: i32| Ok(Some(Outcome::ReturnInt(v)));
        let obj = |h: u32| Ok(Some(Outcome::ReturnObject(h)));
        let bit = |i: u32| if i < 64 { 1u64 << i } else { 0 };
        match (declaring, name) {
            (CM, "getActiveNetwork") => {
                self.net_refresh()?;
                obj(self.services.net.network)
            }
            (CM, "getAllNetworks") => {
                self.net_refresh()?;
                let n = self.services.net.network;
                let arr = self.alloc_array(&format!("[{NET}"), (n != 0) as usize)?;
                if n != 0 {
                    self.array_set(arr, 0, n as u64, 0)?;
                }
                obj(arr)
            }
            (CM, "getNetworkCapabilities" | "getLinkProperties") => {
                self.net_refresh()?;
                if a(1) == 0 || a(1) != self.services.net.network {
                    return obj(0);
                }
                let h = if name == "getLinkProperties" { self.net_link()? } else { self.net_caps()? };
                obj(h)
            }
            (CM, "getNetworkInfo") if sig.starts_with("(L") => {
                self.net_refresh()?;
                if a(1) == 0 || a(1) != self.services.net.network {
                    return obj(0);
                }
                self.call_instance(recv, "getActiveNetworkInfo", "()Landroid/net/NetworkInfo;", &[recv]).map(Some)
            }
            (CM, "bindProcessToNetwork") => int(1),
            (CM, "isDefaultNetworkActive") => {
                self.net_refresh()?;
                int((self.services.net.network != 0) as i32)
            }
            (CM, "isActiveNetworkMetered") => int(0),
            // RESTRICT_BACKGROUND_STATUS_DISABLED
            (CM, "getRestrictBackgroundStatus") => int(1),
            (CM, "getDefaultProxy" | "getBoundNetworkForProcess") => obj(0),
            (CM, "reportNetworkConnectivity") => Ok(Some(Outcome::ReturnVoid)),
            (CM, "unregisterNetworkCallback") => {
                self.services.net.watches.retain(|w| w.callback != a(1));
                Ok(Some(Outcome::ReturnVoid))
            }
            (CM, n) if n.starts_with("register") || n == "requestNetwork" => self.net_watch(args, sig, name).map(Some),
            (CB, _) => Ok(Some(Outcome::ReturnVoid)),
            (EVENT, _) => self.net_deliver(recv).map(Some),
            (NET, "getNetworkHandle") => {
                let id = self.obj_field(recv, NET, "netId", "I") as i64;
                Ok(Some(Outcome::ReturnWide(id << 32 | HANDLE_MAGIC)))
            }
            (NET, "fromNetworkHandle") => {
                let (lo, id) = (a(0), a(1));
                if lo as i64 != HANDLE_MAGIC {
                    return Err(VmError::IllegalArgument("Value passed to fromNetworkHandle() is not a network handle.".into()));
                }
                let now = self.services.net.network;
                if now != 0 && self.obj_field(now, NET, "netId", "I") == id {
                    return obj(now);
                }
                let h = self.alloc_object(NET)?;
                self.set_obj_field(h, NET, "netId", "I", id);
                obj(h)
            }
            (NET, "equals") => {
                let same = self.object_class(a(1)) == Some(NET)
                    && self.obj_field(recv, NET, "netId", "I") == self.obj_field(a(1), NET, "netId", "I");
                int(same as i32)
            }
            (NET, "hashCode") => int((self.obj_field(recv, NET, "netId", "I") as i32).wrapping_mul(11)),
            (NET, "toString") => {
                let id = self.obj_field(recv, NET, "netId", "I");
                obj(self.alloc_string(&id.to_string()))
            }
            // Solo hay una red: la del proceso.
            (NET, "openConnection") => self.call_instance(a(1), "openConnection", "()Ljava/net/URLConnection;", &[a(1)]).map(Some),
            (NET, "getByName" | "getAllByName") => self.call_static_sig("Ljava/net/InetAddress;", name, sig, &args[1..]).map(Some),
            (NET, "getSocketFactory") => self.call_static("Ljavax/net/SocketFactory;", "getDefault", &[]).map(Some),
            (NET, _) => Ok(Some(Outcome::ReturnVoid)),
            (CAPS | REQ, "hasCapability") => int((self.net_bits(recv, "caps") & bit(a(1)) != 0) as i32),
            (CAPS | REQ, "hasTransport") => int((self.net_bits(recv, "transports") & bit(a(1)) != 0) as i32),
            (REQ, "canBeSatisfiedBy") => {
                let (want, on) = (self.net_bits(recv, "caps"), self.net_bits(recv, "transports"));
                let ok = a(1) != 0
                    && want & !self.net_bits(a(1), "caps") == 0
                    && (on == 0 || on & self.net_bits(a(1), "transports") != 0);
                int(ok as i32)
            }
            // SIGNAL_STRENGTH_UNSPECIFIED; el ancho de banda no se mide.
            (CAPS, "getSignalStrength") => int(i32::MIN),
            (CAPS, "getTransportInfo") => obj(0),
            (CAPS, _) => int(0),
            (LINK, "getInterfaceName") => obj(self.obj_field(recv, LINK, "iface", "Ljava/lang/String;")),
            (LINK, "getMtu") => int(self.obj_field(recv, LINK, "mtu", "I") as i32),
            (LINK, "isPrivateDnsActive") => int(0),
            (LINK, _) if sig.ends_with("List;") => {
                let l = self.alloc_object("Ljava/util/ArrayList;")?;
                self.call_instance(l, "<init>", "()V", &[l])?;
                obj(l)
            }
            (LINK, _) => obj(0),
            (BUILDER, "<init>") => {
                let (caps, on) = if a(1) != 0 { (self.net_bits(a(1), "caps"), self.net_bits(a(1), "transports")) } else { (default_request_caps(), 0) };
                self.net_set_bits(recv, "caps", caps);
                self.net_set_bits(recv, "transports", on);
                Ok(Some(Outcome::ReturnVoid))
            }
            (BUILDER, "build") => {
                let h = self.alloc_object(REQ)?;
                for what in ["caps", "transports"] {
                    let bits = self.net_bits(recv, what);
                    self.net_set_bits(h, what, bits);
                }
                obj(h)
            }
            (BUILDER, _) => {
                let what = if name.contains("Transport") { "transports" } else { "caps" };
                let old = self.net_bits(recv, what);
                match name {
                    "addCapability" | "addTransportType" => self.net_set_bits(recv, what, old | bit(a(1))),
                    "removeCapability" | "removeTransportType" => self.net_set_bits(recv, what, old & !bit(a(1))),
                    "clearCapabilities" => self.net_set_bits(recv, what, 0),
                    _ => {}
                }
                obj(recv)
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_route() {
        let head = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n";
        let v4 = format!("{head}wlan0\t00000000\t0100000A\t0003\t0\t0\t600\t00000000\t0\t0\t0\neth0\t00000000\t0100000A\t0003\t0\t0\t100\t00000000\t0\t0\t0\n");
        assert_eq!(default_iface(&v4, ""), Some("eth0".into()));
        // Una ruta local no es salida a internet.
        assert_eq!(default_iface(&format!("{head}eth0\t0000000A\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n"), ""), None);
        let zero = "0".repeat(32);
        let six = |i: &str| format!("{zero} 00 {zero} 00 {zero} 00000400 1 0 1 {i}\n");
        assert_eq!(default_iface(head, &six("wlan0")), Some("wlan0".into()));
        assert_eq!(default_iface(head, &six("lo")), None);
    }

    #[test]
    fn default_request_fits_home_network() {
        assert_eq!(default_request_caps() & !link_caps(), 0);
        assert_eq!(link_caps() >> 17 & 1, 0, "no es un portal cautivo");
    }
}
