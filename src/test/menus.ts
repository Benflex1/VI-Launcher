import { screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'

/** Opens a Select and chooses one of its options. */
export async function choose(select: HTMLElement, option: string | RegExp) {
  await userEvent.click(select)
  await userEvent.click(screen.getByRole('option', { name: option, hidden: true }))
}

/** The labels of all options of a Select. */
export async function optionsOf(select: HTMLElement) {
  await userEvent.click(select)
  const labels = screen.getAllByRole('option', { hidden: true }).map(option => option.getAttribute('aria-label'))
  await userEvent.click(select)
  return labels
}

/** Opens a Menu and chooses one of its actions. */
export async function pick(menu: string | RegExp, action: string | RegExp) {
  await userEvent.click(await screen.findByRole('button', { name: menu }))
  await userEvent.click(screen.getByRole('menuitem', { name: action }))
}

/** The names of all actions of a Menu. */
export async function actionsOf(menu: string | RegExp) {
  await userEvent.click(await screen.findByRole('button', { name: menu }))
  const names = screen.getAllByRole('menuitem').map(action => action.getAttribute('aria-label'))
  await userEvent.keyboard('{Escape}')
  return names
}
