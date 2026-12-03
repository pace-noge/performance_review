import type { components } from '../api/schema'

type Measurement = components['schemas']['MeasurementDto']
type NumericKind = components['schemas']['NumericKindDto']
type ResultKind = NumericKind['type'] | 'date' | 'boolean' | 'rollup'

export interface ResultDraft {
  id: number
  title: string
  kind: ResultKind
  updaters: string[]
  direction: 'increase' | 'decrease'
  updateMethod: components['schemas']['ProgressUpdateMethodDto']
  baseline: string
  target: string
  min: string
  max: string
  currency: string
  date: string
  dateDirection: 'on_or_before' | 'on_or_after'
  boolean: boolean
}

export const kinds: { value: ResultKind; label: string }[] = [
  { value: 'number', label: 'Number' },
  { value: 'percentage', label: 'Percentage' },
  { value: 'rating', label: 'Rating' },
  { value: 'boolean', label: 'Yes or no' },
  { value: 'currency', label: 'Currency' },
  { value: 'date', label: 'Date' },
  { value: 'rollup', label: 'Aligned goals' },
]
export function newResult(id: number): ResultDraft {
  return {
    id, title: '', kind: 'number', updaters: [], direction: 'increase', updateMethod: 'set_current_value',
    baseline: '', target: '', min: '', max: '', currency: '', date: '',
    dateDirection: 'on_or_before', boolean: true,
  }
}

export function measurement(result: ResultDraft): Measurement | null {
  switch (result.kind) {
    case 'rollup': return null
    case 'boolean': return { type: 'boolean', target: result.boolean }
    case 'date': return { type: 'date', target: result.date, direction: result.dateDirection }
    default: {
      const kind: NumericKind = result.kind === 'currency'
        ? { type: 'currency', code: result.currency }
        : result.kind === 'rating'
          ? { type: 'rating', min: result.min, max: result.max }
          : { type: result.kind }
      return { type: 'numeric', kind, baseline: result.baseline, target: result.target, direction: result.direction,
        update_method: kind.type === 'number' || kind.type === 'currency' ? result.updateMethod : 'set_current_value',
      }
    }
  }
}


export function fromMeasurement(id: number, value: Measurement | null | undefined): ResultDraft {
  const draft = newResult(id)
  if (!value) return { ...draft, kind: 'rollup' }
  if (value.type === 'date') return { ...draft, kind: 'date', date: value.target, dateDirection: value.direction }
  if (value.type === 'boolean') return { ...draft, kind: 'boolean', boolean: value.target }
  return {
    ...draft, updateMethod: value.update_method ?? 'set_current_value', kind: value.kind.type, direction: value.direction, baseline: value.baseline, target: value.target,
    currency: value.kind.type === 'currency' ? value.kind.code : '',
    min: value.kind.type === 'rating' ? value.kind.min : '',
    max: value.kind.type === 'rating' ? value.kind.max : '',
  }
}
