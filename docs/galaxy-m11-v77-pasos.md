# Galaxy M11 v77 — cada hilo nativo, de su app

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

El informe de caídas de la v74 dio la causa del reinicio visto con la v73:

    señal 5 código 1 hilo CronetNet
    en libcronet…so+476b98
    | jni_zero.cc:59 Failed to find class org/chromium/net/impl/CronetUrlRequestContext

Cada app tiene sus clases y `FindClass` busca en las de la app a la que pertenece el hilo.
En el PC (`arm.rs`) un hilo nativo nuevo hereda la app de quien lo crea; en el teléfono
`pthread_create` iba directo a la biblioteca del sistema y el hilo tomaba la **última** app
que hubiera ejecutado código nativo. Salir al escritorio en mal momento bastaba: la clase
«no existía» y la biblioteca abortaba el proceso 1.

Ahora `b_pthread_create` (`bionic_abi.rs`) hace lo mismo en los dos: la app de quien crea el
hilo y, si no se sabe, la que cargó la biblioteca (`gil::owner_for`).
Prueba: `native_threads_belong_to_their_creator`.
