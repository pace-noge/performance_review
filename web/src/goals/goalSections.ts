import type { components } from '../api/schema'

export const goalSections = [
  { id: 'individual', title: 'Individual Goals' },
  { id: 'team', title: 'Team Goals' },
  { id: 'organization', title: 'Organization Goals' },
  { id: 'company', title: 'Company Goals' },
] as const satisfies readonly { id: components['schemas']['GoalTypeDto']; title: string }[]
