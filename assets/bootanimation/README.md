# Bootanimation de Raúl (v23)

Secuencia de 60 fotogramas PNG creada por Raúl en Blender
(logo «asteroid» con barrido de brillo, fondo transparente),
pasada el 2026-12-19 como `bootanimation.zip`
(`transparent/0001.png` … `0060.png`, 1867×305).

Aquí van reescalados a 648×106 y cuantizados a paleta de
256 colores con alfa (430 KB en total) para embeberlos en
el init con `include_bytes!`. El init los reproduce en
bucle a 30 fps, centrados sobre fondo blanco (el logo es
oscuro), mientras el Launcher termina de arrancar, y para
en cuanto el escritorio está listo.

Los PNG son binarios: el conector de GitHub no los sube,
igual que el resto de binarios del repo. Viven en el clon
local y dentro del zip TWRP (embebidos en el init).
