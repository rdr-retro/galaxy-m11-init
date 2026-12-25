# Bootanimation de Raúl (v45, «Wake up»)

SVG animado SMIL pasado por Raúl el 2026-12-22
(`ASTEROID_bootanimation_wakeup_aura_texto.svg` (FINAL), 1080×1920,
fondo negro): logo, antenas, ojos, boca/cabeza, aura azul
en bucle, parpadeo y texto «asteroid»: el logo sube a
los 3,05 s y el texto entra a los 3,60 s. Intro de
4,3 s y aura cada 2,65 s.

El init no reproduce SVG: aquí van 139 fotogramas PNG
540×540 cuantizados a paleta (1,2 MB), renderizados del
SVG evaluando sus animaciones SMIL a 20 fps (t=0 a 6,9 s,
recorte centrado en el logo con el aura completa). El
init reproduce los 86 primeros (intro) una vez y luego
repite en bucle el resto (ciclo del aura), decodificando
cada fotograma bajo demanda para no cargar los 139 en
memoria, centrado sobre negro, y para en cuanto el
escritorio está listo.

Los PNG son binarios: el conector de GitHub no los sube,
igual que el resto de binarios del repo. Viven en el clon
local y dentro del zip TWRP (embebidos en el init).
