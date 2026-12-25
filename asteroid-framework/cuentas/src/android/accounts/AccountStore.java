package android.accounts;

import android.net.Uri;
import android.os.IBinder;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Map;

/** Las cuentas del dispositivo: una sola copia para todas las apps. */
final class AccountStore {
    static final class Entry {
        Account account;
        String password;
        String previousName;
        final HashMap<String, String> data = new HashMap<>();
        final HashMap<String, String> tokens = new HashMap<>();
        final LinkedHashMap<String, Integer> visibility = new LinkedHashMap<>();
        Entry(Account account) { this.account = account; }
    }

    private static final Object LOCK = new Object();
    private static ArrayList<Entry> entries;
    private static final ArrayList<AccountAuthenticatorResponse.Sink> PARKED = new ArrayList<>();

    private AccountStore() {}

    // Implementados por ASTEROID en Rust.
    /** La app que está llamando. */
    static native String caller();
    /** Una línea por gestor: tipo, paquete, servicio, nombre, icono, icono pequeño, ajustes y si lleva sus propias claves. */
    static native String authenticators();
    /** ¿Comparten las dos apps una firma comprobada? */
    static native boolean sameSigner(String a, String b);
    /** Arranca el servicio de una app y devuelve lo que da su onBind. */
    static native IBinder bind(String pkg, String service, String action);
    /** Ejecuta con la identidad de otra app. */
    static native void runAs(String pkg, Runnable code);
    private static native String load();
    private static native void save(String text);

    static Object lock() { return LOCK; }

    static int park(AccountAuthenticatorResponse.Sink sink) {
        synchronized (PARKED) {
            int i = PARKED.indexOf(sink);
            if (i >= 0) return i;
            PARKED.add(sink);
            return PARKED.size() - 1;
        }
    }

    static AccountAuthenticatorResponse.Sink parked(int i) { synchronized (PARKED) { return PARKED.get(i); } }

    static ArrayList<Entry> all() {
        if (entries != null) return entries;
        ArrayList<Entry> list = new ArrayList<>();
        Entry e = null;
        String text = load();
        if (text != null) for (String line : text.split("\n")) {
            String[] p = line.split("\t", -1);
            for (int i = 1; i < p.length; i++) p[i] = Uri.decode(p[i]);
            if (p[0].equals("cuenta") && p.length > 2) { e = new Entry(new Account(p[1], p[2])); list.add(e); }
            else if (e == null || p.length < 2) continue;
            else if (p[0].equals("clave")) e.password = p[1];
            else if (p[0].equals("antes")) e.previousName = p[1];
            else if (p.length < 3) continue;
            else if (p[0].equals("dato")) e.data.put(p[1], p[2]);
            else if (p[0].equals("token")) e.tokens.put(p[1], p[2]);
            else if (p[0].equals("ve")) e.visibility.put(p[1], Integer.valueOf(p[2]));
        }
        return entries = list;
    }

    private static void row(StringBuilder b, String kind, String... values) {
        b.append(kind);
        for (String v : values) b.append('\t').append(Uri.encode(v));
        b.append('\n');
    }

    static void store() {
        StringBuilder b = new StringBuilder();
        for (Entry e : all()) {
            row(b, "cuenta", e.account.name, e.account.type);
            if (e.password != null) row(b, "clave", e.password);
            if (e.previousName != null) row(b, "antes", e.previousName);
            for (Map.Entry<String, String> d : e.data.entrySet()) if (d.getValue() != null) row(b, "dato", d.getKey(), d.getValue());
            for (Map.Entry<String, String> d : e.tokens.entrySet()) if (d.getValue() != null) row(b, "token", d.getKey(), d.getValue());
            for (Map.Entry<String, Integer> d : e.visibility.entrySet()) row(b, "ve", d.getKey(), String.valueOf(d.getValue()));
        }
        save(b.toString());
    }

    static Entry find(Account a) {
        if (a == null) throw new IllegalArgumentException("account is null");
        for (Entry e : all()) if (e.account.name.equals(a.name) && e.account.type.equals(a.type)) return e;
        return null;
    }

    static final class Authenticator {
        String type, pkg, service;
        int label, icon, small, prefs;
        boolean customTokens;
    }

    static ArrayList<Authenticator> managers() {
        ArrayList<Authenticator> list = new ArrayList<>();
        for (String line : authenticators().split("\n")) {
            String[] p = line.split("\t", -1);
            if (p.length < 8) continue;
            Authenticator a = new Authenticator();
            a.type = p[0]; a.pkg = p[1]; a.service = p[2];
            a.label = Integer.parseInt(p[3]); a.icon = Integer.parseInt(p[4]); a.small = Integer.parseInt(p[5]); a.prefs = Integer.parseInt(p[6]);
            a.customTokens = p[7].equals("1");
            list.add(a);
        }
        return list;
    }

    static Authenticator manager(String type) {
        for (Authenticator a : managers()) if (a.type.equals(type)) return a;
        return null;
    }

    /** Las apps firmadas como el gestor de la cuenta la llevan con él. */
    static boolean manages(String pkg, String type) {
        Authenticator a = manager(type);
        return a != null && (a.pkg.equals(pkg) || sameSigner(a.pkg, pkg));
    }

    static void requireManager(String type) {
        String who = caller();
        if (!manages(who, type)) throw new SecurityException(who + " cannot access accounts of type: " + type);
    }

    static int visibility(Entry e, String pkg) {
        Integer v = e.visibility.get(pkg);
        if (v != null && v != AccountManager.VISIBILITY_UNDEFINED) return v;
        if (manages(pkg, e.account.type)) return AccountManager.VISIBILITY_VISIBLE;
        v = e.visibility.get(AccountManager.PACKAGE_NAME_KEY_LEGACY_NOT_VISIBLE);
        return v != null && v != AccountManager.VISIBILITY_UNDEFINED ? v : AccountManager.VISIBILITY_USER_MANAGED_NOT_VISIBLE;
    }

    static boolean sees(Entry e, String pkg) {
        int v = visibility(e, pkg);
        return v == AccountManager.VISIBILITY_VISIBLE || v == AccountManager.VISIBILITY_USER_MANAGED_VISIBLE;
    }
}
