; Variante "perf" de Nega.
;
; No duplica el instalador: hereda todo de Nega.iss (misma lista de archivos,
; mismo AppId, mismo runtime autonomo). Solo cambia el nombre del ejecutable y
; la descripcion que se ve en Propiedades del instalador.
#define VariantLabel "Nega (rendimiento)"
#ifndef OutputBaseName
  #define OutputBaseName "Nega-Setup-perf"
#endif
#include "Nega.iss"
