import { nextTick, ref } from "vue";
import { animate, createSpring, stagger } from "animejs";

export interface PartyAnimationTargets {
  bgShockwaveEl: HTMLElement | null;
  spectrumShockwaveEl: HTMLElement | null;
  getPartySlamEl: () => HTMLElement | null;
}

export function usePartyAnimation() {
  const showPartySlam = ref(false);
  let cleanupTimer: number | null = null;

  /**
   * Isolated ~1.5s animejs choreography on entering PAAAARTY mode:
   * - Staggered micro-bounce across `.party-stagger-item` cards & dock
   * - Dual luminous energy shockwaves (ambient backdrop + SpectrumCanvas rim)
   * - Spring-eased editorial `PAAAARTY` typography slam that smoothly dissolves
   */
  async function triggerPartySequence(targets: PartyAnimationTargets) {
    if (cleanupTimer !== null) {
      window.clearTimeout(cleanupTimer);
      cleanupTimer = null;
    }

    showPartySlam.value = true;
    await nextTick();

    animate(".party-stagger-item", {
      translateY: [0, -7, 0],
      scale: [1, 1.015, 1],
      duration: 780,
      delay: stagger(60),
      ease: createSpring({ stiffness: 250, damping: 18 }),
    });

    if (targets.bgShockwaveEl) {
      animate(targets.bgShockwaveEl, {
        scale: [0.28, 2.35],
        opacity: [0.72, 0],
        duration: 1380,
        ease: "outExpo",
      });
    }

    if (targets.spectrumShockwaveEl) {
      animate(targets.spectrumShockwaveEl, {
        scale: [0.92, 1.045],
        opacity: [0.88, 0],
        duration: 1120,
        ease: "outQuart",
      });
    }

    const slamEl = targets.getPartySlamEl();
    if (slamEl) {
      animate(slamEl, {
        scale: [0.72, 1],
        opacity: [0, 1],
        letterSpacing: ["0.26em", "0.08em"],
        duration: 620,
        ease: createSpring({ stiffness: 320, damping: 17 }),
      });

      cleanupTimer = window.setTimeout(() => {
        const currentSlam = targets.getPartySlamEl();
        if (currentSlam) {
          animate(currentSlam, {
            scale: [1, 1.05],
            opacity: [1, 0],
            duration: 420,
            ease: "inOutQuad",
            onComplete: () => {
              showPartySlam.value = false;
            },
          });
        } else {
          showPartySlam.value = false;
        }
      }, 1050);
    }
  }

  function disposePartyAnimation() {
    if (cleanupTimer !== null) {
      window.clearTimeout(cleanupTimer);
      cleanupTimer = null;
    }
  }

  return {
    showPartySlam,
    triggerPartySequence,
    disposePartyAnimation,
  };
}
