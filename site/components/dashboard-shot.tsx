import Image, { type StaticImageData } from 'next/image';
import changeDark from '@/assets/dashboard/change-dark.webp';
import changeLight from '@/assets/dashboard/change-light.webp';
import nowDark from '@/assets/dashboard/now-dark.webp';
import nowLight from '@/assets/dashboard/now-light.webp';
import workflowDark from '@/assets/dashboard/workflow-dark.webp';
import workflowLight from '@/assets/dashboard/workflow-light.webp';

/*
 * A screenshot of `theway dashboard` on a demo home (neutral projects, taken at 1440px and 2x), in the theme the page
 * shows: the light capture by default, the dark one under `.dark`. The frame (border, corners, shadow) comes from the
 * page that places it. Below 640px the capture is shown at twice the width, past the dashboard's sidebar (the first
 * 17% of it), so its text stays readable: the crop runs off the right edge.
 */

const shots: Record<'now' | 'change' | 'workflow', [StaticImageData, StaticImageData]> = {
  now: [nowLight, nowDark],
  change: [changeLight, changeDark],
  workflow: [workflowLight, workflowDark],
};

export function DashboardShot({
  shot,
  alt,
  className = '',
}: {
  shot: keyof typeof shots;
  alt: string;
  className?: string;
}) {
  const [light, dark] = shots[shot];
  const sizes = '(min-width: 1280px) 1216px, (min-width: 640px) 100vw, 200vw';
  return (
    <figure className={`not-prose overflow-hidden ${className}`}>
      <div className="-ml-[34%] w-[200%] sm:ml-0 sm:w-full">
        <Image src={light} alt={alt} sizes={sizes} className="block h-auto w-full dark:hidden" />
        <Image src={dark} alt={alt} sizes={sizes} className="hidden h-auto w-full dark:block" />
      </div>
    </figure>
  );
}
