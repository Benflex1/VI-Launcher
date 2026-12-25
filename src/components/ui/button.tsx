import { clsx } from 'clsx'
import type { ComponentProps } from 'react'

type ButtonProps = ComponentProps<'button'> & {
  /** `primary` is for the one thing a page or question is about, `glass` for
   * what stands beside it on a picture. */
  variant?: 'primary' | 'secondary' | 'quiet' | 'danger' | 'glass'
  size?: 'sm' | 'icon'
}

export function Button({ className, variant = 'primary', size, type = 'button', ...props }: ButtonProps) {
  return <button type={type} className={clsx('btn', `btn-${variant}`, size && `btn-${size}`, className)} {...props} />
}
