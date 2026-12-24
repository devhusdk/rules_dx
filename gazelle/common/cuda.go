package common

import "github.com/bazelbuild/bazel-gazelle/config"

const CudaArchsDirective = "dx_cuda_gpu_archs"

func CudaArchs(c *config.Config) []string {
	if c != nil {
		if archs := As[[]string](c.Exts[CudaArchsDirective]); len(archs) > 0 {
			return archs
		}
	}
	return []string{"sm_89"}
}
