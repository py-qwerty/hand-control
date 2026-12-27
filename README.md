# hand-control

Control del ordenador con las manos y la cámara, en Rust. Proyecto experimental
para macOS.

## Estado

Detecta manos y ojos en vivo con la cámara. Todavía no controla el ordenador.

- **Manos:** 21 articulaciones por mano, y si es la izquierda o la derecha.
- **Ojos:** contorno, pupila y apertura de cada uno.

La detección usa Apple Vision, incluido en macOS: no descarga modelos ni envía
imágenes a ningún sitio.

## Uso

```bash
cargo run -p hand-debug
```

Abre una ventana con la cámara y los puntos detectados. La primera vez, macOS
pide permiso para usar la cámara. **Guardar foto** deja la imagen en
`capturas/`, que git ignora, para estudiar los casos que fallen:

```bash
cargo run -p hand-vision --example detect_photo -- capturas/*.png
```

## Estructura

| Carpeta | Qué contiene |
|---|---|
| `crates/vision` | Cámara, detección de manos y detección de ojos. Sin interfaz |
| `apps/hand-debug` | Ventana para ver y probar la detección |
