/** A change's file and series names. This module imports nothing, so the dashboard's client bundle imports it too. */

export const CHANGE_FILE = "change.yaml"

/** A series member's ID: the series ID, `-`, then a two-digit ordinal. */
export const MEMBER = /^(.+)-(\d{2})$/
