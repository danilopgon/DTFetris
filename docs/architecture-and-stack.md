# Arquitectura y Stack

DTFetris es una aplicación de escritorio Tauri 2 con frontend React/TypeScript y backend Rust para dominio, packing, persistencia y exportación.

## Stack detectado

| Capa | Tecnología |
|---|---|
| Shell de escritorio | Tauri 2 |
| Frontend | Vite 6, React 18, TypeScript 5 |
| Estado | Zustand 5 |
| Preview | React Konva + Konva |
| Estilos | Tailwind CSS 3 sobre tokens de diseño (`src/tokens.css`, colores del icono de la app), IBM Plex Sans local vía `@fontsource` |
| Diálogo de archivo | `@tauri-apps/plugin-dialog` 2 (`open()` con filtros PNG/SVG) |
| Backend local | Rust 2021 via Tauri commands |
| Plugin diálogo Rust | `tauri-plugin-dialog` 2 |
| Serialización | `serde`, `serde_json` |
| Exportación PNG | `image` 0.25 |
| Rasterización SVG | `resvg` 0.43 con `tiny-skia` internamente |
| IDs | `uuid` con feature `v4` |
| Unit tests TS | Vitest, jsdom, React Testing Library, `@testing-library/user-event` |
| E2E | Playwright |

## Comandos principales

| Comando | Uso |
|---|---|
| `npm run dev` | Ejecuta `tauri dev`. |
| `npm run build` | Ejecuta `tauri build`. |
| `npm run test` | Ejecuta Vitest. |
| `npm run test:e2e` | Ejecuta Playwright. |
| `npm run lint` | Ejecuta ESLint sobre `src`. |
| `npm run format` | Formatea `src` con Prettier. |
| `cargo test` en `src-tauri` | Ejecuta tests Rust. |

## Comunicación Frontend-Rust

La comunicación entre React y Rust se realiza mediante Tauri commands.

```rust
#[tauri::command]
fn run_packing(request: PackingRequest) -> Result<PackingResult, String> { ... }
```

```typescript
const result = await invoke<PackingResult>('run_packing', { request })
```

El contrato de packing usa un único payload `PackingRequest` con `sheet` y `designs`, y devuelve `PackingResult` con `sheets` y `unplacedItems`. Tauri serializa y deserializa mediante `serde`; los structs Rust usan `#[serde(rename_all = "camelCase")]` para mantener las claves JSON del frontend (`widthCm`, `imagePath`, `unplacedItems`) aunque los campos internos sigan en `snake_case`.

Los valores de dominio que viajan por el comando son códigos técnicos estables. Por ejemplo, `UnplacedItem.reason` usa valores como `does_not_fit`, no textos de interfaz en español. La UI es responsable de mapear esos códigos a mensajes visibles.

Los errores se modelan como `Result<T, String>` en Rust y se mapean a `Promise` rechazadas en TypeScript.

### Comando de importación

```rust
#[tauri::command(async)]
fn import_design(
    app: AppHandle,
    source_path: String,
    width_cm: f64,
    height_cm: f64,
) -> Result<DesignInput, String> { ... }
```

```typescript
// El componente abre el diálogo y procesa cada ruta secuencialmente:
const paths = await open({ multiple: true, filters: [{ name: 'Imágenes', extensions: ['png', 'svg'] }] })
for (const sourcePath of paths ? (Array.isArray(paths) ? paths : [paths]) : []) {
  const design = await invoke<DesignInput>('import_design', { sourcePath, widthCm, heightCm })
}
```

El flujo de importación es: el componente `DesignList` abre el selector de archivo via `@tauri-apps/plugin-dialog`, obtiene la ruta seleccionada, y llama al store action `importDesign({ sourcePath, widthCm, heightCm })`. El store action delega en el command wrapper `src/commands/index.ts`, que invoca `import_design` en Rust. Rust valida el archivo, detecta los límites visibles y copia el archivo a `app_data_dir/design-assets/{uuid}.{ext}`, devolviendo un `DesignInput` completo.

## Persistencia

La persistencia es responsabilidad exclusiva del backend Rust.

- Estado serializado como JSON con `serde_json`.
- Archivos de imagen almacenados en `app_data_dir`.
- Referencias almacenadas como rutas absolutas en disco.

Esto elimina la necesidad de `IndexedDB` y resuelve el problema de serialización de objetos `File` del navegador.

El contrato es `Job { version: 1, sheetConfig, designs }`. No se confía en placements persistidos: al recuperar se exige recalcular. `save_job({ job, path })` reemplaza atómicamente el JSON elegido en diálogo; `load_job({ path })` valida versión, entradas y archivos antes de devolver el trabajo. Assets siguen en los datos privados de DTFetris; un JSON no es un paquete portable entre equipos.

`domain/assets.rs` centraliza lectura acotada, formato, límites visibles y política SVG. Se usa al importar, guardar/recuperar y exportar. Importación, packing y persistencia usan `#[tauri::command(async)]`; exportación usa `async` + `spawn_blocking`. El frontend bloquea acciones incompatibles y descarta respuestas que pertenecen a un trabajo anterior.

## Exportación PNG

La composición de la imagen final se realiza en Rust con la crate `image`, operando directamente sobre píxeles en memoria.

Para inputs SVG, la crate `image` no puede rasterizar directamente. El pipeline es:

1. `resvg` rasteriza el SVG a bitmap en memoria a la resolución de exportación.
2. `image` composita el bitmap resultante en la plancha junto al resto de diseños.

El output siempre es PNG, independientemente del formato de entrada.

`export_png({ sheets, designs, outputPath })` devuelve `string[]` con rutas reales. Valida todas las copias/placements/assets antes de componer, procesa una plancha en cada iteración y crea archivos exclusivamente (sin sobrescribir). PNG declara densidad con `png::Encoder`; `image` realiza recorte, escala, rotación y composición.

## Preview y seguridad local

Máximos de diseño: `number` en TypeScript y `f64` en Rust, validados en incrementos de 0,01 cm tanto en UI como en commands/MCP. No cambia el JSON v1; planchas y cantidades conservan su regla entera. Los bounds SVG nuevos se miden con escala uniforme a ≥4700 px en el lado mayor; al reinspeccionar un JSON antiguo se conserva y verifica su raster histórico. Preview y exportación usan el sistema de coordenadas persistido, sin migración silenciosa.

- Konva representa todas las hojas; carga una imagen por ruta compartida con `convertFileSrc`, recorta límites normalizados y aplica ajuste centrado/rotación iguales a exportación.
- Protocolo asset habilitado únicamente para `$APPDATA/design-assets/**`; CSP permite el origen local de imágenes y el IPC necesario, no recursos remotos arbitrarios.
- Permisos de diálogo: abrir, guardar y confirmar. No se añaden servicios externos.
- Windows/MSVC: el runner unitario que enlaza comandos Tauri necesita manifiesto common-controls v6; `build.rs` lo genera sin duplicar el manifiesto ya incorporado por Tauri para binarios.

## Adaptador de agente externo

El binario independiente `dtfetris-mcp` comunica por stdin/stdout con un cliente MCP. Reutiliza los servicios existentes de importación, packing, persistencia y exportación; solo añade validación de argumentos/rutas y estado de sesión. No necesita crear un `AppHandle`, abrir ventanas ni escuchar en red. Resuelve el directorio de assets con la misma base e identificador de `tauri.conf.json` que Tauri.

La integración entre agente e interfaz se realiza mediante `Job` JSON, no mediante un segundo store sincronizado. La carpeta de ingesta se autoriza al arrancar el servidor y los destinos se restringen al workspace. Los logs no contaminan stdout. Ver [agent-integration.md](./agent-integration.md).

## Estructura de código relevante

| Ruta | Responsabilidad |
|---|---|
| `src/App.tsx` | Shell principal de UI. |
| `src/components/` | Componentes React: lista, preview y métricas. |
| `src/store/useAppStore.ts` | Estado global Zustand. |
| `src/types/domain.ts` | Tipos compartidos del frontend. |
| `src/commands/index.ts` | Wrappers TypeScript para Tauri commands. |
| `src/utils/units.ts` | Conversiones de unidades. |
| `src-tauri/src/domain/` | Dominio Rust. |
| `src-tauri/src/commands/` | Tauri commands Rust. |
| `src-tauri/tauri.conf.json` | Configuración de la app Tauri. |
