package android.accounts;

import android.app.Activity;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ResolveInfo;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.util.Log;
import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/** Las cuentas del dispositivo y las apps que las gestionan. */
public class AccountManager {
    private static final String TAG = "AccountManager";

    public static final int ERROR_CODE_REMOTE_EXCEPTION = 1;
    public static final int ERROR_CODE_NETWORK_ERROR = 3;
    public static final int ERROR_CODE_CANCELED = 4;
    public static final int ERROR_CODE_INVALID_RESPONSE = 5;
    public static final int ERROR_CODE_UNSUPPORTED_OPERATION = 6;
    public static final int ERROR_CODE_BAD_ARGUMENTS = 7;
    public static final int ERROR_CODE_BAD_REQUEST = 8;
    public static final int ERROR_CODE_BAD_AUTHENTICATION = 9;

    public static final String KEY_ACCOUNT_NAME = "authAccount";
    public static final String KEY_ACCOUNT_TYPE = "accountType";
    public static final String KEY_ACCOUNT_ACCESS_ID = "accountAccessId";
    public static final String KEY_AUTHTOKEN = "authtoken";
    public static final String KEY_INTENT = "intent";
    public static final String KEY_PASSWORD = "password";
    public static final String KEY_ACCOUNTS = "accounts";
    public static final String KEY_ACCOUNT_AUTHENTICATOR_RESPONSE = "accountAuthenticatorResponse";
    public static final String KEY_ACCOUNT_MANAGER_RESPONSE = "accountManagerResponse";
    public static final String KEY_AUTHENTICATOR_TYPES = "authenticator_types";
    public static final String KEY_AUTH_FAILED_MESSAGE = "authFailedMessage";
    public static final String KEY_AUTH_TOKEN_LABEL = "authTokenLabelKey";
    public static final String KEY_BOOLEAN_RESULT = "booleanResult";
    public static final String KEY_ERROR_CODE = "errorCode";
    public static final String KEY_ERROR_MESSAGE = "errorMessage";
    public static final String KEY_USERDATA = "userdata";
    public static final String KEY_LAST_AUTHENTICATED_TIME = "lastAuthenticatedTime";
    public static final String KEY_CALLER_UID = "callerUid";
    public static final String KEY_CALLER_PID = "callerPid";
    public static final String KEY_ANDROID_PACKAGE_NAME = "androidPackageName";
    public static final String KEY_NOTIFY_ON_FAILURE = "notifyOnAuthFailure";
    public static final String KEY_ACCOUNT_SESSION_BUNDLE = "accountSessionBundle";
    public static final String KEY_ACCOUNT_STATUS_TOKEN = "accountStatusToken";
    public static final String ACTION_AUTHENTICATOR_INTENT = "android.accounts.AccountAuthenticator";
    public static final String AUTHENTICATOR_META_DATA_NAME = "android.accounts.AccountAuthenticator";
    public static final String AUTHENTICATOR_ATTRIBUTES_NAME = "account-authenticator";
    public static final String LOGIN_ACCOUNTS_CHANGED_ACTION = "android.accounts.LOGIN_ACCOUNTS_CHANGED";
    public static final String ACTION_ACCOUNT_REMOVED = "android.accounts.action.ACCOUNT_REMOVED";
    public static final String ACTION_VISIBLE_ACCOUNTS_CHANGED = "android.accounts.action.VISIBLE_ACCOUNTS_CHANGED";
    public static final String PACKAGE_NAME_KEY_LEGACY_VISIBLE = "android:accounts:key_legacy_visible";
    public static final String PACKAGE_NAME_KEY_LEGACY_NOT_VISIBLE = "android:accounts:key_legacy_not_visible";
    public static final int VISIBILITY_UNDEFINED = 0;
    public static final int VISIBILITY_VISIBLE = 1;
    public static final int VISIBILITY_USER_MANAGED_VISIBLE = 2;
    public static final int VISIBILITY_NOT_VISIBLE = 3;
    public static final int VISIBILITY_USER_MANAGED_NOT_VISIBLE = 4;

    private final Context context;
    private final Handler main = new Handler(Looper.getMainLooper());

    private AccountManager(Context context) { this.context = context; }

    public static AccountManager get(Context context) {
        if (context == null) throw new IllegalArgumentException("context is null");
        return new AccountManager(context);
    }

    // ---- consultas ----

    public AuthenticatorDescription[] getAuthenticatorTypes() {
        ArrayList<AuthenticatorDescription> out = new ArrayList<>();
        for (AccountStore.Authenticator a : AccountStore.managers()) {
            out.add(new AuthenticatorDescription(a.type, a.pkg, a.label, a.icon, a.small, a.prefs, a.customTokens));
        }
        return out.toArray(new AuthenticatorDescription[0]);
    }

    private static Account[] visible(String type, String pkg) {
        synchronized (AccountStore.lock()) {
            ArrayList<Account> out = new ArrayList<>();
            for (AccountStore.Entry e : AccountStore.all()) {
                if ((type == null || type.equals(e.account.type)) && AccountStore.sees(e, pkg)) out.add(e.account);
            }
            return out.toArray(new Account[0]);
        }
    }

    public Account[] getAccounts() { return visible(null, AccountStore.caller()); }
    public Account[] getAccountsByType(String type) { return visible(type, AccountStore.caller()); }

    public Account[] getAccountsByTypeForPackage(String type, String packageName) {
        String who = AccountStore.caller();
        if (!who.equals(packageName) && (type == null || !AccountStore.manages(who, type))) return new Account[0];
        return visible(type, packageName);
    }

    public String getPassword(Account account) {
        AccountStore.requireManager(account.type);
        synchronized (AccountStore.lock()) { AccountStore.Entry e = AccountStore.find(account); return e == null ? null : e.password; }
    }

    public String getUserData(Account account, String key) {
        if (key == null) throw new IllegalArgumentException("key is null");
        AccountStore.requireManager(account.type);
        synchronized (AccountStore.lock()) { AccountStore.Entry e = AccountStore.find(account); return e == null ? null : e.data.get(key); }
    }

    public String getPreviousName(Account account) {
        synchronized (AccountStore.lock()) { AccountStore.Entry e = AccountStore.find(account); return e == null ? null : e.previousName; }
    }

    public String peekAuthToken(Account account, String authTokenType) {
        if (authTokenType == null) throw new IllegalArgumentException("authTokenType is null");
        AccountStore.requireManager(account.type);
        synchronized (AccountStore.lock()) { AccountStore.Entry e = AccountStore.find(account); return e == null ? null : e.tokens.get(authTokenType); }
    }

    // ---- cambios: solo el gestor de la cuenta ----

    public boolean addAccountExplicitly(Account account, String password, Bundle userdata) { return addAccountExplicitly(account, password, userdata, null); }

    public boolean addAccountExplicitly(Account account, String password, Bundle userdata, Map<String, Integer> visibility) {
        if (account == null) throw new IllegalArgumentException("account is null");
        AccountStore.requireManager(account.type);
        synchronized (AccountStore.lock()) {
            if (AccountStore.find(account) != null) return false;
            AccountStore.Entry e = new AccountStore.Entry(new Account(account.name, account.type));
            e.password = password;
            if (userdata != null) for (String k : userdata.keySet()) e.data.put(k, userdata.getString(k));
            if (visibility != null) e.visibility.putAll(visibility);
            AccountStore.all().add(e);
            AccountStore.store();
        }
        changed(null);
        return true;
    }

    public boolean removeAccountExplicitly(Account account) {
        AccountStore.requireManager(account.type);
        return drop(account);
    }

    private boolean drop(Account account) {
        synchronized (AccountStore.lock()) {
            AccountStore.Entry e = AccountStore.find(account);
            if (e == null) return false;
            AccountStore.all().remove(e);
            AccountStore.store();
        }
        changed(account);
        return true;
    }

    private interface Change { void apply(AccountStore.Entry e); }

    private static boolean edit(Account account, Change change) {
        if (account == null) throw new IllegalArgumentException("account is null");
        AccountStore.requireManager(account.type);
        synchronized (AccountStore.lock()) {
            AccountStore.Entry e = AccountStore.find(account);
            if (e == null) return false;
            change.apply(e);
            AccountStore.store();
            return true;
        }
    }

    public void setPassword(Account account, String password) {
        edit(account, e -> { e.password = password; e.tokens.clear(); });
        changed(null);
    }
    public void clearPassword(Account account) { setPassword(account, null); }
    public void setUserData(Account account, String key, String value) {
        if (key == null) throw new IllegalArgumentException("key is null");
        edit(account, e -> e.data.put(key, value));
    }
    public void setAuthToken(Account account, String authTokenType, String authToken) {
        if (authTokenType == null) throw new IllegalArgumentException("authTokenType is null");
        edit(account, e -> e.tokens.put(authTokenType, authToken));
    }
    public boolean notifyAccountAuthenticated(Account account) {
        return edit(account, e -> e.data.put(KEY_LAST_AUTHENTICATED_TIME, String.valueOf(System.currentTimeMillis())));
    }

    public void invalidateAuthToken(String accountType, String authToken) {
        if (accountType == null) throw new IllegalArgumentException("accountType is null");
        if (authToken == null) return;
        synchronized (AccountStore.lock()) {
            boolean any = false;
            for (AccountStore.Entry e : AccountStore.all()) {
                if (e.account.type.equals(accountType)) any |= e.tokens.values().removeAll(Arrays.asList(authToken));
            }
            if (any) AccountStore.store();
        }
    }

    // ---- visibilidad ----

    public boolean setAccountVisibility(Account account, String packageName, int visibility) {
        boolean ok = edit(account, e -> e.visibility.put(packageName, visibility));
        if (ok) changed(null);
        return ok;
    }
    public int getAccountVisibility(Account account, String packageName) {
        AccountStore.requireManager(account.type);
        synchronized (AccountStore.lock()) {
            AccountStore.Entry e = AccountStore.find(account);
            return e == null ? VISIBILITY_NOT_VISIBLE : AccountStore.visibility(e, packageName);
        }
    }
    public Map<Account, Integer> getAccountsAndVisibilityForPackage(String packageName, String accountType) {
        AccountStore.requireManager(accountType);
        HashMap<Account, Integer> out = new HashMap<>();
        synchronized (AccountStore.lock()) {
            for (AccountStore.Entry e : AccountStore.all()) if (e.account.type.equals(accountType)) out.put(e.account, AccountStore.visibility(e, packageName));
        }
        return out;
    }
    public Map<String, Integer> getPackagesAndVisibilityForAccount(Account account) {
        AccountStore.requireManager(account.type);
        synchronized (AccountStore.lock()) {
            AccountStore.Entry e = AccountStore.find(account);
            return e == null ? new HashMap<>() : new HashMap<>(e.visibility);
        }
    }

    // ---- avisos ----

    private static final class Watcher {
        OnAccountsUpdateListener listener;
        Handler handler;
        List<String> types;
        String pkg;
        void tell() {
            handler.post(() -> {
                ArrayList<Account> out = new ArrayList<>();
                for (Account a : visible(null, pkg)) if (types == null || types.contains(a.type)) out.add(a);
                listener.onAccountsUpdated(out.toArray(new Account[0]));
            });
        }
    }

    private static final ArrayList<Watcher> WATCHERS = new ArrayList<>();

    public void addOnAccountsUpdatedListener(OnAccountsUpdateListener listener, Handler handler, boolean updateImmediately) {
        addOnAccountsUpdatedListener(listener, handler, updateImmediately, null);
    }
    public void addOnAccountsUpdatedListener(OnAccountsUpdateListener listener, Handler handler, boolean updateImmediately, String[] accountTypes) {
        if (listener == null) throw new IllegalArgumentException("the listener is null");
        Watcher w = new Watcher();
        w.listener = listener;
        w.handler = handler != null ? handler : main;
        w.types = accountTypes == null ? null : Arrays.asList(accountTypes);
        w.pkg = AccountStore.caller();
        synchronized (WATCHERS) {
            for (Watcher o : WATCHERS) if (o.listener == listener) throw new IllegalStateException("this listener is already registered");
            WATCHERS.add(w);
        }
        if (updateImmediately) w.tell();
    }
    public void removeOnAccountsUpdatedListener(OnAccountsUpdateListener listener) {
        if (listener == null) throw new IllegalArgumentException("listener is null");
        synchronized (WATCHERS) {
            for (int i = WATCHERS.size() - 1; i >= 0; i--) if (WATCHERS.get(i).listener == listener) WATCHERS.remove(i);
        }
    }

    private void changed(Account removed) {
        ArrayList<Watcher> all;
        synchronized (WATCHERS) { all = new ArrayList<>(WATCHERS); }
        for (Watcher w : all) w.tell();
        context.sendBroadcast(new Intent(LOGIN_ACCOUNTS_CHANGED_ACTION));
        if (removed != null) {
            context.sendBroadcast(new Intent(ACTION_ACCOUNT_REMOVED).putExtra(KEY_ACCOUNT_NAME, removed.name).putExtra(KEY_ACCOUNT_TYPE, removed.type));
        }
    }

    // ---- peticiones a la app que gestiona la cuenta ----

    private interface Ask { Bundle to(AbstractAccountAuthenticator a, AccountAuthenticatorResponse r) throws Exception; }
    private interface Read<V> { V from(Bundle b) throws AuthenticatorException; }

    private static final Read<Bundle> WHOLE = b -> b;
    private static final Read<Boolean> YES_NO = b -> {
        if (!b.containsKey(KEY_BOOLEAN_RESULT)) throw new AuthenticatorException("no result in response");
        return b.getBoolean(KEY_BOOLEAN_RESULT);
    };

    /** Una petición en marcha. */
    private final class Request<V> implements AccountManagerFuture<V>, AccountAuthenticatorResponse.Sink {
        private final CountDownLatch done = new CountDownLatch(1);
        private final Activity activity;
        private final Handler handler;
        private final AccountManagerCallback<V> callback;
        private final Read<V> read;
        private String manager;
        private V value;
        private Exception failure;
        private boolean cancelled;

        Request(Activity activity, Handler handler, AccountManagerCallback<V> callback, Read<V> read) {
            this.activity = activity;
            this.handler = handler;
            this.callback = callback;
            this.read = read;
        }

        Request<V> start(String type, Ask ask) {
            AccountStore.Authenticator a = AccountStore.manager(type);
            if (a == null) {
                error(ERROR_CODE_BAD_ARGUMENTS, "no hay ninguna app que gestione cuentas " + type);
                return this;
            }
            manager = a.pkg;
            // Como en Android: el servicio se crea en el hilo principal y la
            // petición se atiende en otro, con la identidad de su app.
            Runnable bind = () -> {
                IBinder binder;
                try {
                    binder = AccountStore.bind(a.pkg, a.service, ACTION_AUTHENTICATOR_INTENT);
                } catch (RuntimeException e) {
                    Log.w(TAG, "no arranca " + a.service, e);
                    binder = null;
                }
                if (!(binder instanceof AbstractAccountAuthenticator.Transport)) {
                    error(ERROR_CODE_REMOTE_EXCEPTION, "bind failure");
                    return;
                }
                AbstractAccountAuthenticator target = ((AbstractAccountAuthenticator.Transport) binder).target;
                new Thread(() -> AccountStore.runAs(a.pkg, () -> {
                    try {
                        Bundle r = ask.to(target, new AccountAuthenticatorResponse(this));
                        if (r != null) result(r);
                    } catch (NetworkErrorException e) {
                        error(ERROR_CODE_NETWORK_ERROR, e.getMessage());
                    } catch (UnsupportedOperationException e) {
                        error(ERROR_CODE_UNSUPPORTED_OPERATION, "not supported");
                    } catch (Exception e) {
                        Log.w(TAG, "fallo en " + a.service, e);
                        error(ERROR_CODE_REMOTE_EXCEPTION, String.valueOf(e.getMessage()));
                    }
                }), "Binder:cuentas").start();
            };
            if (Looper.myLooper() == Looper.getMainLooper()) bind.run(); else main.post(bind);
            return this;
        }

        @Override public void result(Bundle r) {
            if (r == null) { error(ERROR_CODE_INVALID_RESPONSE, "null bundle returned"); return; }
            Intent intent = r.getParcelable(KEY_INTENT);
            if (intent != null) {
                // Una app solo puede abrir pantallas suyas en nombre del sistema.
                if (!manager.equals(target(intent))) { error(ERROR_CODE_INVALID_RESPONSE, "KEY_INTENT resolved to an Activity in another package"); return; }
                if (activity != null) {
                    main.post(() -> AccountStore.runAs(manager, () -> activity.startActivity(intent)));
                    return; // la pantalla responderá al acabar
                }
            }
            if (r.getInt(KEY_ERROR_CODE, 0) != 0) { error(r.getInt(KEY_ERROR_CODE), r.getString(KEY_ERROR_MESSAGE)); return; }
            try {
                finish(read.from(r), null);
            } catch (AuthenticatorException e) {
                finish(null, e);
            }
        }

        private String target(Intent intent) {
            ComponentName c = intent.getComponent();
            if (c != null) return c.getPackageName();
            ResolveInfo i = context.getPackageManager().resolveActivity(intent, 0);
            return i == null || i.activityInfo == null ? null : i.activityInfo.packageName;
        }

        @Override public void error(int code, String message) {
            Log.i(TAG, "respuesta con error " + code + ": " + message);
            switch (code) {
                case ERROR_CODE_CANCELED: cancel(true); break;
                case ERROR_CODE_NETWORK_ERROR: finish(null, new IOException(message)); break;
                case ERROR_CODE_UNSUPPORTED_OPERATION: finish(null, new AuthenticatorException(new UnsupportedOperationException(message))); break;
                case ERROR_CODE_BAD_ARGUMENTS: finish(null, new AuthenticatorException(new IllegalArgumentException(message))); break;
                default: finish(null, new AuthenticatorException(message));
            }
        }

        private void finish(V v, Exception e) {
            synchronized (this) {
                if (done.getCount() == 0) return;
                value = v;
                failure = e;
                done.countDown();
            }
            if (callback != null) (handler != null ? handler : main).post(() -> callback.run(this));
        }

        void ready(V v) { finish(v, null); }

        @Override public boolean cancel(boolean mayInterruptIfRunning) {
            synchronized (this) {
                if (done.getCount() == 0) return false;
                cancelled = true;
            }
            finish(null, new OperationCanceledException());
            return true;
        }
        @Override public boolean isCancelled() { return cancelled; }
        @Override public boolean isDone() { return done.getCount() == 0; }

        @Override public V getResult() throws OperationCanceledException, IOException, AuthenticatorException { return getResult(0, null); }

        @Override public V getResult(long timeout, TimeUnit unit) throws OperationCanceledException, IOException, AuthenticatorException {
            if (!isDone() && Looper.myLooper() == Looper.getMainLooper()) {
                throw new IllegalStateException("calling this from your main thread can lead to deadlock");
            }
            try {
                if (unit == null) done.await(); else if (!done.await(timeout, unit)) throw new OperationCanceledException();
            } catch (InterruptedException e) {
                throw new OperationCanceledException(e);
            }
            if (failure instanceof OperationCanceledException) throw (OperationCanceledException) failure;
            if (failure instanceof IOException) throw (IOException) failure;
            if (failure instanceof AuthenticatorException) throw (AuthenticatorException) failure;
            return value;
        }
    }

    private Bundle signed(Bundle options) {
        Bundle b = options == null ? new Bundle() : new Bundle(options);
        b.putString(KEY_ANDROID_PACKAGE_NAME, AccountStore.caller());
        b.putInt(KEY_CALLER_UID, context.getApplicationInfo().uid);
        b.putInt(KEY_CALLER_PID, android.os.Process.myPid());
        return b;
    }

    private static void need(Object o, String what) { if (o == null) throw new IllegalArgumentException(what + " is null"); }

    public AccountManagerFuture<Bundle> addAccount(String accountType, String authTokenType, String[] requiredFeatures, Bundle options,
            Activity activity, AccountManagerCallback<Bundle> callback, Handler handler) {
        need(accountType, "accountType");
        Bundle o = signed(options);
        return new Request<>(activity, handler, callback, WHOLE).start(accountType, (a, r) -> a.addAccount(r, accountType, authTokenType, requiredFeatures, o));
    }

    public AccountManagerFuture<Bundle> startAddAccountSession(String accountType, String authTokenType, String[] requiredFeatures, Bundle options,
            Activity activity, AccountManagerCallback<Bundle> callback, Handler handler) {
        need(accountType, "accountType");
        Bundle o = signed(options);
        return new Request<>(activity, handler, callback, WHOLE).start(accountType, (a, r) -> a.startAddAccountSession(r, accountType, authTokenType, requiredFeatures, o));
    }

    public AccountManagerFuture<Bundle> finishSession(Bundle sessionBundle, Activity activity, AccountManagerCallback<Bundle> callback, Handler handler) {
        need(sessionBundle, "sessionBundle");
        String type = sessionBundle.getString(KEY_ACCOUNT_TYPE);
        need(type, "accountType");
        return new Request<>(activity, handler, callback, WHOLE).start(type, (a, r) -> a.finishSession(r, type, sessionBundle));
    }

    public AccountManagerFuture<Bundle> confirmCredentials(Account account, Bundle options, Activity activity, AccountManagerCallback<Bundle> callback, Handler handler) {
        need(account, "account");
        return new Request<>(activity, handler, callback, WHOLE).start(account.type, (a, r) -> a.confirmCredentials(r, account, options));
    }

    public AccountManagerFuture<Bundle> updateCredentials(Account account, String authTokenType, Bundle options, Activity activity,
            AccountManagerCallback<Bundle> callback, Handler handler) {
        need(account, "account");
        return new Request<>(activity, handler, callback, WHOLE).start(account.type, (a, r) -> a.updateCredentials(r, account, authTokenType, options));
    }

    public AccountManagerFuture<Bundle> editProperties(String accountType, Activity activity, AccountManagerCallback<Bundle> callback, Handler handler) {
        need(accountType, "accountType");
        return new Request<>(activity, handler, callback, WHOLE).start(accountType, (a, r) -> a.editProperties(r, accountType));
    }

    public AccountManagerFuture<Boolean> hasFeatures(Account account, String[] features, AccountManagerCallback<Boolean> callback, Handler handler) {
        need(account, "account");
        need(features, "features");
        return new Request<>(null, handler, callback, YES_NO).start(account.type, (a, r) -> a.hasFeatures(r, account, features));
    }

    public AccountManagerFuture<Bundle> getAuthToken(Account account, String authTokenType, Bundle options, Activity activity,
            AccountManagerCallback<Bundle> callback, Handler handler) {
        return token(account, authTokenType, options, activity, false, callback, handler);
    }

    public AccountManagerFuture<Bundle> getAuthToken(Account account, String authTokenType, boolean notifyAuthFailure,
            AccountManagerCallback<Bundle> callback, Handler handler) {
        return token(account, authTokenType, null, null, notifyAuthFailure, callback, handler);
    }

    public AccountManagerFuture<Bundle> getAuthToken(Account account, String authTokenType, Bundle options, boolean notifyAuthFailure,
            AccountManagerCallback<Bundle> callback, Handler handler) {
        return token(account, authTokenType, options, null, notifyAuthFailure, callback, handler);
    }

    private AccountManagerFuture<Bundle> token(Account account, String type, Bundle options, Activity activity, boolean notify,
            AccountManagerCallback<Bundle> callback, Handler handler) {
        need(account, "account");
        need(type, "authTokenType");
        String who = AccountStore.caller();
        Request<Bundle> request = new Request<>(activity, handler, callback, WHOLE);
        AccountStore.Authenticator manager = AccountStore.manager(account.type);
        boolean own = AccountStore.manages(who, account.type);
        // Con claves propias decide el gestor, que sabe quién pregunta. Si no,
        // solo sus apps: aún no hay pantalla para pedir permiso al usuario.
        if (!own && (manager == null || !manager.customTokens)) throw new SecurityException(who + " cannot use the account");
        boolean store = manager != null && !manager.customTokens;
        if (store) synchronized (AccountStore.lock()) {
            AccountStore.Entry e = AccountStore.find(account);
            String saved = e == null ? null : e.tokens.get(type);
            if (saved != null) { request.ready(tokenBundle(account, saved)); return request; }
        }
        Bundle o = signed(options);
        o.putBoolean(KEY_NOTIFY_ON_FAILURE, notify);
        return request.start(account.type, (a, r) -> {
            Bundle b = a.getAuthToken(r, account, type, o);
            String token = b == null ? null : b.getString(KEY_AUTHTOKEN);
            if (store && token != null) edit(account, e -> e.tokens.put(type, token));
            return b;
        });
    }

    private static Bundle tokenBundle(Account a, String token) {
        Bundle b = new Bundle();
        b.putString(KEY_ACCOUNT_NAME, a.name);
        b.putString(KEY_ACCOUNT_TYPE, a.type);
        b.putString(KEY_AUTHTOKEN, token);
        return b;
    }

    public String blockingGetAuthToken(Account account, String authTokenType, boolean notifyAuthFailure)
            throws OperationCanceledException, IOException, AuthenticatorException {
        Bundle b = getAuthToken(account, authTokenType, notifyAuthFailure, null, null).getResult();
        return b == null ? null : b.getString(KEY_AUTHTOKEN);
    }

    public AccountManagerFuture<String> getAuthTokenLabel(String accountType, String authTokenType, AccountManagerCallback<String> callback, Handler handler) {
        return new Request<String>(null, handler, callback, b -> b.getString(KEY_AUTH_TOKEN_LABEL)).start(accountType, (a, r) -> {
            Bundle b = new Bundle();
            b.putString(KEY_AUTH_TOKEN_LABEL, a.getAuthTokenLabel(authTokenType));
            return b;
        });
    }

    public AccountManagerFuture<Account[]> getAccountsByTypeAndFeatures(String type, String[] features, AccountManagerCallback<Account[]> callback, Handler handler) {
        need(type, "type");
        Account[] all = getAccountsByType(type);
        Request<Account[]> request = new Request<>(null, handler, callback, b -> (Account[]) b.getParcelableArray(KEY_ACCOUNTS));
        if (all.length == 0 || features == null || features.length == 0) { request.ready(all); return request; }
        new Thread(() -> {
            ArrayList<Account> out = new ArrayList<>();
            for (Account a : all) {
                try {
                    if (hasFeatures(a, features, null, null).getResult()) out.add(a);
                } catch (Exception e) {
                    Log.w(TAG, "hasFeatures", e);
                }
            }
            request.ready(out.toArray(new Account[0]));
        }, "cuentas").start();
        return request;
    }

    public AccountManagerFuture<Boolean> removeAccount(Account account, AccountManagerCallback<Boolean> callback, Handler handler) {
        return remove(account, null, YES_NO, callback, handler);
    }
    public AccountManagerFuture<Bundle> removeAccount(Account account, Activity activity, AccountManagerCallback<Bundle> callback, Handler handler) {
        return remove(account, activity, WHOLE, callback, handler);
    }
    private <V> AccountManagerFuture<V> remove(Account account, Activity activity, Read<V> read, AccountManagerCallback<V> callback, Handler handler) {
        need(account, "account");
        AccountStore.requireManager(account.type);
        return new Request<>(activity, handler, callback, read).start(account.type, (a, r) -> {
            Bundle b = a.getAccountRemovalAllowed(r, account);
            if (b != null && b.getBoolean(KEY_BOOLEAN_RESULT) && !b.containsKey(KEY_INTENT)) drop(account);
            return b;
        });
    }

    public AccountManagerFuture<Account> renameAccount(Account account, String newName, AccountManagerCallback<Account> callback, Handler handler) {
        need(account, "account");
        if (newName == null || newName.isEmpty()) throw new IllegalArgumentException("newName is empty or null.");
        Account renamed = new Account(newName, account.type);
        edit(account, e -> { e.previousName = account.name; e.account = renamed; e.tokens.clear(); });
        Request<Account> request = new Request<>(null, handler, callback, b -> renamed);
        request.ready(renamed);
        changed(account);
        return request;
    }

    /** El selector de cuentas es una pantalla del sistema; aún no la hay. */
    public static Intent newChooseAccountIntent(Account selectedAccount, List<Account> allowableAccounts, String[] allowableAccountTypes,
            String descriptionOverrideText, String addAccountAuthTokenType, String[] addAccountRequiredFeatures, Bundle addAccountOptions) {
        return new Intent("android.accounts.action.CHOOSE_ACCOUNT").putExtra("allowableAccountTypes", allowableAccountTypes);
    }
    @Deprecated
    public static Intent newChooseAccountIntent(Account selectedAccount, ArrayList<Account> allowableAccounts, String[] allowableAccountTypes,
            boolean alwaysPromptForAccount, String descriptionOverrideText, String addAccountAuthTokenType, String[] addAccountRequiredFeatures, Bundle addAccountOptions) {
        return newChooseAccountIntent(selectedAccount, allowableAccounts, allowableAccountTypes, descriptionOverrideText, addAccountAuthTokenType, addAccountRequiredFeatures, addAccountOptions);
    }
}
