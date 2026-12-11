import { expect, test } from '@playwright/test'
import { installBrowserMocks } from './browser-mocks'

test('máximos decimales: importar, editar, guardar, recuperar, generar y exportar (IPC simulado)', async ({
  page,
}) => {
  await installBrowserMocks(page)
  await page.goto('/')
  await page.getByRole('button', { name: /Seleccionar.*PNG.*SVG/ }).click()
  const width = page.getByRole('spinbutton', { name: 'Ancho máximo en centímetros', exact: true })
  const height = page.getByRole('spinbutton', { name: 'Alto máximo en centímetros', exact: true })
  await width.fill('2.801')
  await height.fill('4.59')
  await expect(page.getByRole('button', { name: 'Importar diseño', exact: true })).toBeDisabled()
  await width.fill('2.80')
  await expect(width).toHaveAttribute('step', '0.01')
  expect(await width.evaluate((input: HTMLInputElement) => input.validity.valid)).toBe(true)
  await page.getByRole('button', { name: 'Importar diseño', exact: true }).click()
  await page.getByRole('button', { name: 'Editar logo.svg', exact: true }).click()
  await page.getByLabel('Ancho máximo (cm)', { exact: true }).fill('2.79')
  await page.getByRole('button', { name: 'Guardar cambios', exact: true }).click()
  await page.getByRole('button', { name: 'Guardar trabajo', exact: true }).click()
  await expect(page.getByText('Trabajo guardado.')).toBeVisible()
  expect(await page.evaluate(() => window.browserMocks.savedJob?.designs[0])).toMatchObject({
    widthCm: 2.79,
    heightCm: 4.59,
  })
  await page.getByRole('button', { name: 'Abrir trabajo', exact: true }).click()
  await page.getByRole('button', { name: 'Generar planchas', exact: true }).click()
  await page.getByRole('button', { name: /Exportar PNG/ }).click()
  const calls = await page.evaluate(() => window.browserMocks.calls)
  expect(calls.find((c) => c.command === 'import_design')?.args).toMatchObject({
    widthCm: 2.8,
    heightCm: 4.59,
  })
  expect(calls.find((c) => c.command === 'export_png')?.args).toMatchObject({
    designs: [{ widthCm: 2.79, heightCm: 4.59 }],
  })
})
