import type { components } from '../api/schema'

export type Template = components['schemas']['TemplateSchema']
export type Indicator = components['schemas']['IndicatorSchema']
export type Category = components['schemas']['CategorySchema']
export type Role = components['schemas']['ReviewerRoleSchema']
export type Question = components['schemas']['QuestionSchema']
export type RatingLevel = components['schemas']['RatingLevelSchema']

export const roles: { title: string; value: Role }[] = [
  { title: 'Self', value: 'self_review' }, { title: 'Peer', value: 'peer' },
  { title: 'Manager', value: 'manager' }, { title: 'Assigned evaluator', value: 'evaluator' },
]
export const purposes: { title: string; value: Template['purpose'] }[] = [
  { title: 'Self review', value: 'self_review' }, { title: 'Peer review', value: 'peer_review' },
  { title: 'Evaluation', value: 'evaluation' }, { title: 'Competency', value: 'competency' },
]
const legacyColors = {
  red: '#FEE2E2', amber: '#FEF3C7', blue: '#DBEAFE', teal: '#CCFBF1', purple: '#F3E8FF', gray: '#E2E8F0',
}
const colors = Object.values(legacyColors)

export function legendColor(value: string): string {
  if (/^#[\da-f]{6}$/i.test(value)) return value
  return Object.hasOwn(legacyColors, value)
    ? legacyColors[value as keyof typeof legacyColors]
    : legacyColors.gray
}

export function legendStyle(value: string) {
  const backgroundColor = legendColor(value)
  const rgb = [1, 3, 5].map(offset => parseInt(backgroundColor.slice(offset, offset + 2), 16) / 255)
  const weights = [0.2126, 0.7152, 0.0722]
  const luminance = rgb.reduce((sum, channel, index) =>
    sum + weights[index]! * (channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4), 0)
  return { backgroundColor, color: luminance > 0.179 ? '#000000' : '#FFFFFF' }
}

export function starterLevels(): RatingLevel[] {
  return ['Below expectations', 'Needs improvement', 'Meets expectations', 'Exceeds expectations', 'Exceptional'].map((label, index) => ({
    level: index + 1, label, description: '', score: String(index * 25), color: colors[index]!,
  }))
}

export function newQuestion(type: Question['type']): Question {
  switch (type) {
    case 'rating': return { type, levels: starterLevels() }
    case 'points': return { type, maximum: '20', increment: '1' }
    case 'percentage': return { type, increment: '1' }
    case 'yes_no': return { type, expected: null }
    case 'long_text': return { type }
    case 'single_select':
    case 'multi_select': return { type, options: ['', ''] }
  }
}

export function newIndicator(previous?: Indicator): Indicator {
  return {
    id: crypto.randomUUID(), name: '', prompt: '', guidance: '',
    question: previous ? copy(previous.question) : newQuestion('long_text'), required: true,
    allow_not_observed: false, require_comment: false, scored: previous?.scored ?? false, weight: null,
  }
}

export function newCategory(): Category {
  return { id: crypto.randomUUID(), name: '', weight: null, indicators: [newIndicator()] }
}

export function newTemplate(purpose?: Template['purpose']): Template {
  const template: Template = {
    name: '', instructions: '', purpose: purpose ?? 'evaluation', scoring_enabled: false, categories: [],
    legend: ['0', '60', '75', '85', '95'].map((minimum, index) => ({
      minimum, label: String(index + 1), description: '', color: colors[index]!,
    })),
    show_numeric_score: true,
  }
  if (!purpose) return template
  const category = newCategory()
  const item = category.indicators[0]!
  template.name = purposes.find(entry => entry.value === purpose)!.title
  item.allow_not_observed = purpose === 'peer_review'
  switch (purpose) {
    case 'self_review':
      category.name = 'Reflection'
      item.name = 'Accomplishments'
      item.prompt = 'What results are you most proud of this period? Give one example and explain its impact.'
      break
    case 'peer_review':
      category.name = 'Collaboration'
      item.name = 'Working together'
      item.prompt = 'What did this colleague do that helped the team? Describe a situation you observed directly.'
      break
    case 'evaluation':
      category.name = 'Delivery and results'
      item.name = 'Delivery reliability'
      item.prompt = 'How consistently did this employee meet agreed commitments during the review period?'
      item.question = newQuestion('rating')
      item.require_comment = true
      break
    case 'competency':
      category.name = 'Communication'
      item.name = 'Communicates risks early'
      item.prompt = 'How consistently were delivery risks shared before they affected the team? Consider situations you observed directly.'
      item.question = {
        type: 'rating',
        levels: [
          { level: 1, label: 'Foundational', description: 'Identifies risks with guidance.', score: null, color: legacyColors.amber },
          { level: 2, label: 'Proficient', description: 'Flags risks early and independently.', score: null, color: legacyColors.blue },
          { level: 3, label: 'Expert', description: 'Anticipates risks and helps others respond.', score: null, color: legacyColors.teal },
        ],
      }
      break
  }
  template.categories.push(category)
  return template
}

export function move<T>(items: T[], index: number, change: number) {
  const target = index + change
  if (target < 0 || target >= items.length) return
  const [item] = items.splice(index, 1)
  if (item !== undefined) items.splice(target, 0, item)
}

// Templates are JSON payloads. Copy nested settings without retaining Vue proxies or shared arrays.
export function copy<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}

export function duplicateIndicator(indicator: Indicator): Indicator {
  return { ...copy(indicator), id: crypto.randomUUID() }
}

export function convertLegacyTemplate(definition: Template, role: Role): Template {
  const result = copy(definition)
  result.scoring_enabled = result.scored_roles?.includes(role) ?? false
  delete result.scored_roles
  result.categories = result.categories.flatMap(category => {
    category.indicators = category.indicators.filter(item => item.roles?.includes(role))
    if (!category.indicators.length) return []
    if (!result.scoring_enabled) category.weight = null
    for (const item of category.indicators) {
      delete item.roles
      if (!result.scoring_enabled) {
        item.scored = false
        item.weight = null
      }
    }
    return [category]
  })
  return result
}
