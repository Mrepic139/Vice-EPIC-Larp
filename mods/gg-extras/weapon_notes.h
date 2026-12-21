// What each character carried before a weapon set, one note per character (GG Extras' Give weapon set, GG Police's
// Police loadout). Kerosene's Loadouts path takes away what it swaps, so a note given back to another character would
// cost them their own weapons: a note is found by the model of the character it was taken from, and only by that.
// The notes live as long as the addon's file is loaded, so switching the addon off and on keeps them.
#pragma once
#include <algorithm>
#include <cstdint>

#include "larp_bridge.h"

struct WeaponNotes {
    struct Note {
        uint64_t who = 0;  // the character's model; 0: free
        uint32_t w[larpbridge::kMaxLoadout] = {};
        uint32_t n = 0;
    };
    Note notes[8];  // the story's characters, and room for Kerosene's Play as NPC

    Note* of(uint64_t who) {
        for (Note& x : notes)
            if (who && x.who == who) return &x;
        return nullptr;
    }
    Note* free() {
        for (Note& x : notes)
            if (!x.who) return &x;
        return nullptr;
    }
    bool any() const {
        for (const Note& x : notes)
            if (x.who) return true;
        return false;
    }
    static void forget(Note* x) { *x = Note{}; }
};
