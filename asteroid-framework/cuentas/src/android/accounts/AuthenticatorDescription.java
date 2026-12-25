package android.accounts;

/** Una app que gestiona cuentas de un tipo. */
public class AuthenticatorDescription {
    public final String type;
    public final int labelId;
    public final int iconId;
    public final int smallIconId;
    public final int accountPreferencesId;
    public final String packageName;
    public final boolean customTokens;

    public AuthenticatorDescription(String type, String packageName, int labelId, int iconId, int smallIconId, int prefId, boolean customTokens) {
        if (type == null) throw new IllegalArgumentException("type cannot be null");
        if (packageName == null) throw new IllegalArgumentException("packageName cannot be null");
        this.type = type;
        this.packageName = packageName;
        this.labelId = labelId;
        this.iconId = iconId;
        this.smallIconId = smallIconId;
        this.accountPreferencesId = prefId;
        this.customTokens = customTokens;
    }

    public AuthenticatorDescription(String type, String packageName, int labelId, int iconId, int smallIconId, int prefId) {
        this(type, packageName, labelId, iconId, smallIconId, prefId, false);
    }

    private AuthenticatorDescription(String type) {
        this.type = type;
        packageName = null;
        labelId = iconId = smallIconId = accountPreferencesId = 0;
        customTokens = false;
    }

    public static AuthenticatorDescription newKey(String type) {
        if (type == null) throw new IllegalArgumentException("type cannot be null");
        return new AuthenticatorDescription(type);
    }

    @Override public int hashCode() { return type.hashCode(); }
    @Override public boolean equals(Object o) { return o instanceof AuthenticatorDescription && type.equals(((AuthenticatorDescription) o).type); }
    @Override public String toString() { return "AuthenticatorDescription {type=" + type + "}"; }
}
