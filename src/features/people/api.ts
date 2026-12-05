import { invoke } from "@tauri-apps/api/core";

import type {
  MergePeopleResult,
  PersonDetail,
  PersonListItem,
  PersonUpdateInput,
} from "./types";

export function listPeople(query: string | null): Promise<PersonListItem[]> {
  return invoke<PersonListItem[]>("list_people", { query });
}

export function getPerson(personId: string): Promise<PersonDetail> {
  return invoke<PersonDetail>("get_person", { personId });
}

export function updatePerson(
  personId: string,
  input: PersonUpdateInput,
): Promise<PersonDetail> {
  return invoke<PersonDetail>("update_person", { personId, input });
}

export function mergePeople(
  sourcePersonId: string,
  targetPersonId: string,
): Promise<MergePeopleResult> {
  return invoke<MergePeopleResult>("merge_people", {
    sourcePersonId,
    targetPersonId,
  });
}

export function deletePerson(personId: string): Promise<void> {
  return invoke<void>("delete_person", { personId });
}
