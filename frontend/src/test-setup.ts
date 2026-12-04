// Runs before every unit test file: no test has a sleeping server to wake (warmup.test.tsx switches it back on).
import { disableWarmup } from './warmup'

disableWarmup(true)
