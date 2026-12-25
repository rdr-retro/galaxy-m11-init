package android.accounts;

import android.os.Bundle;
import android.os.Parcel;
import android.os.Parcelable;

/** Por aquí devuelve su respuesta la app que gestiona la cuenta. */
public class AccountAuthenticatorResponse implements Parcelable {
    interface Sink {
        void result(Bundle result);
        void error(int code, String message);
    }

    private final Sink sink;

    AccountAuthenticatorResponse(Sink sink) { this.sink = sink; }

    public void onResult(Bundle result) { sink.result(result); }
    public void onRequestContinued() {}
    public void onError(int errorCode, String errorMessage) { sink.error(errorCode, errorMessage); }

    // Todas las apps viven en el mismo proceso: basta con pasar el objeto.
    @Override public int describeContents() { return 0; }
    @Override public void writeToParcel(Parcel dest, int flags) { dest.writeInt(AccountStore.park(sink)); }

    public static final Creator<AccountAuthenticatorResponse> CREATOR = new Creator<AccountAuthenticatorResponse>() {
        @Override public AccountAuthenticatorResponse createFromParcel(Parcel p) { return new AccountAuthenticatorResponse(AccountStore.parked(p.readInt())); }
        @Override public AccountAuthenticatorResponse[] newArray(int size) { return new AccountAuthenticatorResponse[size]; }
    };
}
