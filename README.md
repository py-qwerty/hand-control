# hand-control

Control del ordenador con las manos y la cámara, en Rust. Proyecto experimental
para macOS.

## Estado

Mueve el cursor y hace clic con el índice y el pulgar:

| Dedos | Qué hace |
|---|---|
| Separados | Nada: puedes mover la mano sin mover el cursor |
| Ligeramente juntos | Mueve el cursor. Aparece un recuadro alrededor de la mano que equivale a toda la pantalla |
| Tocándose | Clic; si además mueves la mano, arrastra |

También puede detectar los ojos (contorno, pupila y apertura), aún sin usarlos.

La detección usa Apple Vision, incluido en macOS: no descarga modelos ni envía
imágenes a ningún sitio.

## Uso

```bash
cargo run -p hand-debug
```

1. La primera vez, macOS pide permiso para usar la cámara.
2. Pulsa **Calibrar** y sigue los tres pasos. El resultado se guarda en
   `hand-control.toml`, que git ignora.
3. Practica con la pantalla en miniatura, que no toca tu ratón.
4. Marca **Controlar el ratón de verdad**. Necesita el permiso de Accesibilidad.
   Para pararlo, separa los dedos, desmarca la casilla o pulsa Esc con la ventana
   delante.

**Guardar foto** deja la imagen en `capturas/`, que git ignora, para estudiar los
casos que fallen:

```bash
cargo run -p hand-vision --example detect_photo -- capturas/*.png
```

## Estructura

| Carpeta | Qué contiene |
|---|---|
| `crates/vision` | Cámara, detección de manos y detección de ojos |
| `crates/gesture` | Medida de la pinza, fases, calibración y ajustes |
| `crates/mouse` | Movimiento y clic del ratón del sistema |
| `apps/hand-debug` | Ventana para ver, calibrar y probar |
