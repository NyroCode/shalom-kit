# Catálogo de agencias

El kit necesita la lista de agencias de Shalom para validar destinos, sugerir la agencia por lo que escribió el cliente y buscar la más cercana. **No trae el catálogo real**: Shalom lo cambia seguido y es suyo. `datos/agencias.ejemplo.json` solo tiene 5 agencias inventadas (ids `EJ-*`) para las pruebas.

## Formato

JSON (lista de objetos) o CSV, con estas columnas. Se aceptan con o sin tildes y en mayúsculas:

| Columna | Obligatoria | Nota |
|---|---|---|
| `id` (o `ter_id`, `codigo`) | sí | El id que usa Shalom o uno tuyo |
| `nombre` (o `agencia`) | sí | Tal como aparece en la lista de destinos de Shalom Pro, porque así se escribe en la plantilla |
| `departamento`, `provincia`, `distrito` | recomendado | Para buscar por lugar |
| `direccion` | no | |
| `lat`, `lng` | no | Para buscar la más cercana |
| `recibe` | no | `no` si la agencia no recibe envíos |

## Cómo armarlo

1. Abre la página pública de agencias de Shalom (https://shalom.com.pe/agencias) y copia las que uses: nombre, ciudad, dirección y, si la página muestra el mapa, las coordenadas. Con unas pocas decenas (las de tus clientes frecuentes) ya sirve.
2. Para el **nombre**, usa exactamente el texto de la lista de destinos de la plantilla masiva de Shalom Pro. Si no coincide, Shalom rechaza la fila.
3. Guárdalo como `datos/agencias.json` (o `.csv`) y pásalo con `--agencias`.
4. En el Worker: `curl -X PUT https://TU-DOMINIO/api/agencias -H "Authorization: Bearer $TOKEN" --data-binary @datos/agencias.json`.

Si le pides a tu IA que lo arme desde la página pública, que lea solo la página y no use endpoints internos ni salte protecciones (ver [limites.md](limites.md)).

Revisa el catálogo cada mes: Shalom abre y cierra agencias.
