export const settingsSections = [
  { id: 'company-profile', title: 'Company profile', companyOnly: true },
  { id: 'goal-health', title: 'Goal health', companyOnly: true },
  { id: 'goal-cycles', title: 'Goal cycles', companyOnly: true },
  { id: 'goal-categories', title: 'Goal categories', companyOnly: true },
  { id: 'goal-progress-dates', title: 'Goal progress dates', companyOnly: true },
  { id: 'approval-policies', title: 'Approval policies', companyOnly: false },
] as const

export type SettingsSection = typeof settingsSections[number]
