import type { components } from '../api/schema'

export type HealthStatus = components['schemas']['HealthStatusDto']
export type GoalHealth = components['schemas']['GoalHealthDto']

export const healthLabels: Record<HealthStatus, string> = {
  on_track: 'On track',
  at_risk: 'At risk',
  off_track: 'Off track',
}

export const healthColors: Record<HealthStatus, string> = {
  on_track: 'success',
  at_risk: 'warning',
  off_track: 'error',
}

export function healthLabel(health: GoalHealth) {
  const status = health.owner_status ?? health.system_status
  return status ? healthLabels[status] : health.manual_only ? 'No check-in yet' : 'No progress reported'
}
