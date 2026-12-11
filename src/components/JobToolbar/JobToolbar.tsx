import { confirm, open, save } from '@tauri-apps/plugin-dialog'
import { useEffect, useState } from 'react'
import { exportPng, loadJob, saveJob } from '../../commands'
import { useAppStore } from '../../store/useAppStore'
import { isPositiveIntegerCm, isValidGapCm, isValidMarginCm } from '../../types/domain'
import logo from '../../assets/logo.png'

type Props = { onBusyChange: (busy: boolean) => void }

function gapInMm(gapCm = 0): string {
  return String(Number((gapCm * 10).toPrecision(15)))
}

export default function JobToolbar({ onBusyChange }: Props) {
  const config = useAppStore((s) => s.sheetConfig)
  const designs = useAppStore((s) => s.designs)
  const sheets = useAppStore((s) => s.sheets)
  const stale = useAppStore((s) => s.isLayoutStale)
  const optimizing = useAppStore((s) => s.isOptimizing)
  const importing = useAppStore((s) => s.isImporting)
  const unplaced = useAppStore((s) => s.unplacedItems)
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const [path, setPath] = useState('')
  const [sheetWidth, setSheetWidth] = useState(String(config.widthCm))
  const [sheetHeight, setSheetHeight] = useState(String(config.heightCm))
  const [sheetGapMm, setSheetGapMm] = useState(gapInMm(config.gapCm))
  const [sheetMarginMm, setSheetMarginMm] = useState(gapInMm(config.marginCm))
  const pendingSize =
    sheetWidth !== String(config.widthCm) ||
    sheetHeight !== String(config.heightCm) ||
    sheetGapMm !== gapInMm(config.gapCm) ||
    sheetMarginMm !== gapInMm(config.marginCm)
  const validSize =
    isPositiveIntegerCm(Number(sheetWidth)) &&
    isPositiveIntegerCm(Number(sheetHeight)) &&
    sheetGapMm.trim() !== '' &&
    isValidGapCm(Number(sheetGapMm) / 10) &&
    sheetMarginMm.trim() !== '' &&
    isValidMarginCm(Number(sheetMarginMm) / 10, Number(sheetWidth), Number(sheetHeight))
  useEffect(() => {
    setSheetWidth(String(config.widthCm))
    setSheetHeight(String(config.heightCm))
    setSheetGapMm(gapInMm(config.gapCm))
    setSheetMarginMm(gapInMm(config.marginCm))
  }, [config.widthCm, config.heightCm, config.gapCm, config.marginCm])

  async function perform(action: () => Promise<void>) {
    setBusy(true)
    onBusyChange(true)
    setMessage('')
    setError('')
    try {
      await action()
    } catch (err) {
      setError(errorMessage(err))
    } finally {
      setBusy(false)
      onBusyChange(false)
    }
  }

  async function handleSave() {
    const destination = await save({
      title: 'Guardar trabajo DTF',
      defaultPath: path || 'trabajo-dtf.json',
      filters: [{ name: 'Trabajo DTF', extensions: ['json'] }],
    })
    if (!destination) return
    const state = useAppStore.getState()
    await saveJob(
      { version: 1, sheetConfig: state.sheetConfig, designs: state.designs },
      destination,
    )
    setPath(destination)
    setMessage('Trabajo guardado. Los diseños se conservan en los datos locales de DTFetris.')
  }

  async function handleLoad() {
    if (
      designs.length &&
      !(await confirm(
        'Abrir otro trabajo sustituirá el actual. Guarda primero si quieres conservar los cambios.',
        { title: 'Abrir trabajo', kind: 'warning' },
      ))
    )
      return
    const source = await open({
      title: 'Abrir trabajo DTF',
      multiple: false,
      filters: [{ name: 'Trabajo DTF', extensions: ['json'] }],
    })
    if (!source || Array.isArray(source)) return
    const job = await loadJob(source)
    useAppStore.getState().restoreJob(job)
    setPath(source)
    setMessage('Trabajo recuperado. Pulsa Generar planchas para recalcular y exportar.')
  }

  async function handleExport() {
    const destination = await save({
      title: 'Exportar todas las planchas a 300 DPI',
      defaultPath: 'plancha.png',
      filters: [{ name: 'Imagen PNG', extensions: ['png'] }],
    })
    if (!destination) return
    const files = await exportPng(sheets, designs, destination)
    setMessage(`Exportación completada: ${files.length} archivo(s). ${files.join(' · ')}`)
  }

  // One filled control at a time: import (sidebar) with no designs, then generate, then export.
  const exportReady = !pendingSize && sheets.length > 0 && !stale && unplaced.length === 0
  const locked = busy || optimizing || importing

  return (
    <>
      <header className="shell-top flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-b border-rule bg-paper-2 px-4 py-2">
        <div className="flex min-w-0 items-center gap-3">
          <img src={logo} alt="" width={28} height={28} className="shrink-0" />
          <h1 className="title">DTFetris</h1>
          {path && <p className="help min-w-0 truncate">Trabajo: {path}</p>}
        </div>
        <fieldset disabled={locked} className="flex flex-wrap gap-2">
          <button type="button" className="btn" onClick={() => perform(handleLoad)}>
            Abrir trabajo
          </button>
          <button
            type="button"
            className="btn"
            disabled={pendingSize}
            onClick={() => perform(handleSave)}
          >
            Guardar trabajo
          </button>
          <button
            type="button"
            className={exportReady ? 'btn btn-primary' : 'btn'}
            disabled={pendingSize || !sheets.length || stale || unplaced.length > 0}
            onClick={() => perform(handleExport)}
          >
            Exportar PNG · 300 DPI
          </button>
        </fieldset>
      </header>
      <div className="shell-config space-y-3 border-b border-rule px-6 py-4">
        <fieldset disabled={locked} className="flex flex-wrap items-end gap-3">
          <label>
            <span className="label">Ancho de plancha (cm)</span>
            <input
              className="field field-num"
              type="number"
              min="1"
              step="1"
              value={sheetWidth}
              onChange={(e) => setSheetWidth(e.target.value)}
            />
          </label>
          <label>
            <span className="label">Alto de plancha (cm)</span>
            <input
              className="field field-num"
              type="number"
              min="1"
              step="1"
              value={sheetHeight}
              onChange={(e) => setSheetHeight(e.target.value)}
            />
          </label>
          <label>
            <span className="label">Separación entre diseños (mm)</span>
            <input
              className="field field-num"
              type="number"
              min="0"
              step="any"
              value={sheetGapMm}
              onChange={(e) => setSheetGapMm(e.target.value)}
            />
          </label>
          <label>
            <span className="label">Margen exterior (mm)</span>
            <input
              className="field field-num"
              type="number"
              min="0"
              step="any"
              value={sheetMarginMm}
              onChange={(e) => setSheetMarginMm(e.target.value)}
            />
          </label>
          <button
            type="button"
            className="btn"
            disabled={!pendingSize || !validSize}
            onClick={() => {
              useAppStore
                .getState()
                .setSheetSize(
                  Number(sheetWidth),
                  Number(sheetHeight),
                  Number(sheetGapMm) / 10,
                  Number(sheetMarginMm) / 10,
                )
              setSheetWidth(String(Number(sheetWidth)))
              setSheetHeight(String(Number(sheetHeight)))
              setSheetGapMm(gapInMm(Number(sheetGapMm) / 10))
              setSheetMarginMm(gapInMm(Number(sheetMarginMm) / 10))
              setMessage('Configuración actualizada. Genera de nuevo las planchas.')
            }}
          >
            Aplicar configuración
          </button>
          <button
            type="button"
            className={exportReady || !designs.length ? 'btn' : 'btn btn-primary'}
            disabled={pendingSize || !designs.length}
            aria-busy={optimizing}
            onClick={() =>
              perform(async () => {
                await useAppStore.getState().generateSheets()
                setMessage('Composición calculada. Revisa todas las planchas antes de exportar.')
              })
            }
          >
            {optimizing ? 'Distribuyendo…' : 'Generar planchas'}
          </button>
        </fieldset>
        {pendingSize && (
          <p role="status" className="notice">
            {validSize
              ? 'Aplica la configuración antes de generar, guardar o exportar.'
              : 'La plancha requiere centímetros enteros mayores que cero, separación finita mayor o igual que cero y un margen exterior que deje sitio dentro de la plancha.'}
          </p>
        )}
        {busy && (
          <p role="status" className="help">
            Procesando…
          </p>
        )}
        {message && (
          <p role="status" className="msg-ok break-words">
            {message}
          </p>
        )}
        {error && (
          <p role="alert" className="msg-error break-words">
            {error}
          </p>
        )}
        {unplaced.length > 0 && (
          <div role="alert" className="notice">
            <p>
              No se pueden exportar todas las copias: {unplaced.length} no caben. Amplía la plancha,
              reduce sus medidas máximas o la separación, o permite rotación y vuelve a generar.
            </p>
            <ul className="mt-1 list-disc pl-5">
              {[...new Set(unplaced.map((item) => item.designId))].map((id) => (
                <li key={id}>{designs.find((d) => d.id === id)?.name ?? id}</li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </>
  )
}

function errorMessage(error: unknown): string {
  if (error instanceof Error) return error.message
  const code = String(error)
  const messages: Record<string, string> = {
    invalid_dimensions:
      'Revisa las medidas: plancha en cm enteros positivos y diseños con precisión de 0,01 cm.',
    invalid_quantity: 'Introduce cantidades enteras mayores que cero e importa al menos un diseño.',
    invalid_design: 'Revisa los datos de los diseños antes de generar.',
    too_many_items: 'El trabajo tiene demasiadas copias. Divídelo en trabajos más pequeños.',
    packing_limit_exceeded:
      'El trabajo supera el límite de 1000 copias o su composición es demasiado compleja. Divídelo en trabajos más pequeños.',
    invalid_design_id:
      'Hay diseños con identificadores repetidos o vacíos. Vuelve a importar los diseños afectados.',
  }
  return (
    messages[code] ??
    (/[áéíóúñ¿ ]/i.test(code) && code.includes(' ')
      ? code
      : `No se pudo completar la operación (${code}). Revisa el archivo y los permisos e inténtalo de nuevo.`)
  )
}
