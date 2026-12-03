export const requiredField = (value: unknown) =>
  (typeof value === 'string' ? value.trim().length > 0 : value != null) || 'This field is required.'

export const decimalField = (value: string) =>
  /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/.test(value?.trim() ?? '') || 'Enter a number without separators.'
