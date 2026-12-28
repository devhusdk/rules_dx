package ownership

import (
	"reflect"
	"testing"
)

func TestReadBicep(t *testing.T) {
	cases := map[string]struct {
		content string
		want    bicepFile
	}{
		"modules": {
			content: "module a 'a.bicep' = {}\ntest t 't.bicep' = {}\nusing 'u.bicep'\nextends 'e.bicepparam'\nimport {x} from 'i.bicep'\n",
			want:    bicepFile{modules: []string{"a.bicep", "t.bicep", "u.bicep", "e.bicepparam", "i.bicep"}},
		},
		"comments": {
			content: "// module a 'a.bicep'\n/* using 'b.bicep' */ using 'c.bicep' // 'br:h/x:1'",
			want:    bicepFile{modules: []string{"c.bicep"}},
		},
		"interpolation and quotes": {
			content: "var n = 'it\\'s ${x}-${'from'} {'\nmodule a 'a.bicep' = {}\nmodule b 'b-${n}.bicep' = {}\nvar d = '''\nusing 'no.bicep'\n'''",
			want:    bicepFile{modules: []string{"a.bicep"}},
		},
		"registry": {
			content: "module a 'br:Host.io/m/a:1' = {}\nimport {t} from 'br/public:avm/t:2'\nmodule b 'br/alias:b:1' = {}\nmodule c 'ts:sub/rg/c:1' = {}\nimport 'az@1.0.0'\n",
			want:    bicepFile{registry: []string{"br:host.io/m/a:1", "br:mcr.microsoft.com/bicep/avm/t:2"}},
		},
		"loads": {
			content: "var a = loadTextContent('a.txt')\nvar b = sys.loadJsonContent( 'b.json', '$.x')\nvar c = loadFileAsBase64(name)\nvar d = loadYamlContent('d.yaml')",
			want:    bicepFile{loads: []string{"a.txt", "b.json", "d.yaml"}},
		},
		"property names": {
			content: "var o = { module: 'm', using: 'u', from: 'f' }",
		},
		"unclosed": {
			content: "module a 'a.bicep' = {}\n/* module b 'b.bicep'\n'",
			want:    bicepFile{modules: []string{"a.bicep"}},
		},
	}
	for name, test := range cases {
		if got := readBicep([]byte(test.content)); !reflect.DeepEqual(got, test.want) {
			t.Errorf("%s: readBicep = %+v, want %+v", name, got, test.want)
		}
	}
}
