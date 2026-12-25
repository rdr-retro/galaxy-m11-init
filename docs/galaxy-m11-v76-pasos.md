# Galaxy M11 v76 — quien espera, no estorba

Fecha: 2026-12-25. Llega por **Ajustes > About device > Updates**.

Abrir la tienda en frío tarda 22 s y la v75 (LTO y perfil de uso) no lo bajó. El perfil
del teléfono decía otra cosa: el 18 % de las muestras en `syscall` y cerca de la mitad del
tiempo sin CPU. El hilo principal solo trabajaba 0,4 s de los 4 a 8 que tarda en el PC.

**Causa**: `blocking_wait` despertaba a cada hilo parado cada 2 ms para que mirase si ya
estaba lo suyo. Con decenas de hilos de grupo (`ThreadPoolExecutor`) el testigo no paraba
de cambiar de manos y el que trabajaba apenas avanzaba.

**Ahora** (`sched.rs`): `blocking_wait_on(on, …)` duerme en `WState::Poll { on }` y
`wake_polls(on)` despierta a quien espera ese objeto. Avisan: colas, `FutureTask`,
`AsyncTask`, `Lock`, `Condition`, `Semaphore`, `CountDownLatch`, monitores y clases a medio
inicializar. Por si faltase un aviso se vuelve a mirar cada vez más espaciado: hasta 250 ms
si hay quien avise y hasta 16 ms si no.
