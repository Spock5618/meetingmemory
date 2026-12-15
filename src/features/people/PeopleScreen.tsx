import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { PeopleList } from "./PeopleList";
import { PersonDetail } from "./PersonDetail";
import { usePeopleStore } from "./usePeopleStore";

const SEARCH_DEBOUNCE_MS = 250;

export function PeopleScreen() {
  const { t } = useTranslation();
  const people = usePeopleStore((state) => state.people);
  const selectedId = usePeopleStore((state) => state.selectedId);
  const listLoading = usePeopleStore((state) => state.listLoading);
  const loadPeople = usePeopleStore((state) => state.loadPeople);
  const selectPerson = usePeopleStore((state) => state.selectPerson);
  const [search, setSearch] = useState("");

  useEffect(() => {
    const timer = window.setTimeout(() => {
      void loadPeople(search);
    }, SEARCH_DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [search, loadPeople]);

  useEffect(() => {
    if (selectedId || people.length === 0) {
      return;
    }
    const first = people[0];
    if (first) {
      void selectPerson(first.id);
    }
  }, [people, selectedId, selectPerson]);

  return (
    <section className="flex flex-col gap-5">
      <div className="flex flex-col gap-1">
        <h1 className="text-3xl font-semibold tracking-tight">
          {t("people.listTitle")}
        </h1>
        <p className="text-sm text-muted-foreground">{t("people.screenHint")}</p>
      </div>

      <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,340px)_minmax(0,1fr)]">
        <PeopleList
          people={people}
          selectedId={selectedId}
          query={search}
          loading={listLoading}
          onQuery={setSearch}
          onSelect={(personId) => void selectPerson(personId)}
        />
        <div className="min-w-0">
          <PersonDetail people={people} />
        </div>
      </div>
    </section>
  );
}
