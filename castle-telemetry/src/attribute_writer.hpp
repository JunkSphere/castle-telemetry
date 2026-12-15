#pragma once
#include "attributes.hpp"
#include "within_tick.hpp"
#include <algorithm>
#include <map>
#include <string>
#include <vector>
#include <utility>

// Only used by the background writer. Inputs are detached names and numeric
// rows. There is deliberately no VM, file path, or live pointer reader here.
namespace ct {
class AttributeWriter {
    struct Text { std::string text; uint32_t status; };
    struct Field { uint32_t id; bool declared; };
    struct Row {
        uint32_t id;
        AttrItem v;
        bool operator<(const Row& o)const{return id<o.id;}
        bool same(const Row& o)const{
            return v.status==o.v.status&&v.type==o.v.type&&v.bits==o.v.bits&&
                   v.object==o.v.object&&v.cookie==o.v.cookie;
        }
    };
    struct Pending {
        uint64_t uid=0,tick=0;
        uint32_t failure=0;
        std::vector<AttrItem> rows;
    };
    using Key=std::pair<uint32_t,uint64_t>;
    std::map<uint32_t,Pending> pages;
    std::map<std::pair<uint32_t,uint16_t>,Text> names;
    std::map<std::string,Field> fields;
    std::map<Key,std::vector<Row>> old;
    size_t row_count=0;
    uint64_t sampled=0,partial=0,changes=0;
    static std::string quote(const std::string& s){
        constexpr char hex[]="0123456789abcdef";
        std::string out="\"";
        for(unsigned char c:s){
            if(c=='"'||c=='\\'){out.push_back('\\');out.push_back(char(c));}
            else if(c<32||c>=127){out+="\\u00";out.push_back(hex[c>>4]);out.push_back(hex[c&15]);}
            else out.push_back(char(c));
        }
        return out+"\"";
    }
    static std::string num(uint64_t n){return std::to_string(n);}
    static void append(std::string& a,const std::string& b){if(!a.empty())a+=',';a+=b;}
    const Text& text(uint32_t ctx,uint16_t n)const{
        static const Text empty{"",1},unknown{"",0};
        if(!n)return empty;
        auto it=names.find({ctx,n});
        return it==names.end()?unknown:it->second;
    }
    std::string path(uint32_t ctx,const AttrItem& v,const std::vector<std::string>& paths,uint32_t& flags)const{
        std::string p;
        if(v.parent){
            if(v.parent>paths.size()||paths[v.parent-1].empty()){flags|=AttributeProtocol;return {};}
            p=paths[v.parent-1];
        }
        if(v.source==Element)return p+"["+num(v.name)+"]";
        if(v.source==Length)return p+".length";
        if(v.source==Child)p="@child";
        if(v.source==Instance)p="@instance";
        const auto& name=text(ctx,v.name);
        if(name.status!=1){flags|=AttributeName;return p+"[@id"+num(v.name)+"]";}
        const auto& s=name.text;
        if(s.empty()||s.find_first_of(".[]\"\\@")!=std::string::npos)
            return p+"["+quote(s)+"]";
        return p.empty()?s:p+"."+s;
    }
    std::string record(uint32_t ctx,const Row& row,uint32_t& flags)const{
        auto& v=row.v;
        std::string s="["+num(row.id)+","+num(v.status)+","+num(v.type)+","+num(v.bits);
        if(v.type==String) {
            const auto& t=text(ctx,uint16_t(v.bits));
            if(t.status!=1)flags|=AttributeString;
            s+=","+quote(t.text)+","+num(t.status);
        }else if(v.object)s+=","+num(v.object)+","+num(v.cookie);
        return s+"]";
    }
    std::string write_value(uint32_t ctx,const WriteCell& v)const{
        if(v.status==ReadStatus::Missing)return "null";
        std::string cell="["+num(v.type)+","+num(v.bits);
        if(v.type==String){
            const auto& t=text(ctx,uint16_t(v.bits));
            cell+=","+quote(t.text)+","+num(t.status);
        }else if(is_object(v.type))cell+=","+num(v.object)+","+num(v.cookie);
        return cell+"]";
    }
public:
    std::string writes(uint32_t ctx,const PropertyWrite* rows,unsigned count)const{
        std::string result;
        for(unsigned i=0;i<count;i++){
            const auto& w=rows[i];
            const auto& key=text(ctx,w.key);
            const auto name=key.status==1?key.text:("@name#"+num(w.key));
            append(result,"["+num(w.order)+","+num(w.qpc)+","+num(w.uid)+","+quote(name)+","+
                   write_value(ctx,w.before)+","+write_value(ctx,w.after)+"]");
        }
        return "["+result+"]";
    }
    void intern(uint32_t ctx,uint16_t n,const char* str,unsigned status){
        names[{ctx,n}]={str,status};
    }
    void page(uint32_t ctx,uint64_t tick,uint64_t uid,unsigned start,const AttrItem* rows,unsigned count){
        auto& p=pages[ctx];
        if(!start){p.tick=tick;p.uid=uid;p.failure=0;p.rows.clear();}
        if(p.uid!=uid||p.tick!=tick||start!=p.rows.size()||count>AttrPerPage||start+count>AttrLimit){
            p.failure|=AttributeProtocol;return;
        }
        p.rows.insert(p.rows.end(),rows,rows+count);
    }
    std::string finish(uint32_t ctx,uint64_t tick,uint64_t uid,uint32_t expected,uint32_t flags){
        auto& p=pages[ctx];
        if(!expected){p.rows.clear();p.failure=0;}
        if(p.rows.size()!=expected||(expected&&(p.uid!=uid||p.tick!=tick))){
            p.rows.clear();flags|=AttributeProtocol;
        }
        flags|=p.failure;
        if(!uid)flags|=AttributeNoIdentity;
        if(old.size()>=4096||row_count>400000){old.clear();row_count=0;}
        const Key key{ctx,uid};
        auto existing=old.find(key);
        const bool reset=existing==old.end()||!uid;
        std::vector<Row> prior;
        if(!reset){prior.swap(existing->second);row_count-=prior.size();}
        std::vector<std::string> paths;
        std::vector<Row> now;
        std::string added,delta;
        now.reserve(p.rows.size());paths.reserve(p.rows.size());
        for(auto& v:p.rows){
            auto name=path(ctx,v,paths,flags);
            if(name.size()>1024){name.clear();flags|=AttributeName;}
            paths.push_back(name);
            if(name.empty())continue;
            auto it=fields.find(name);
            if(it==fields.end()){
                if(fields.size()>=UINT32_MAX){flags|=AttributeCap;continue;}
                const uint32_t id=uint32_t(fields.size()+1);
                it=fields.emplace(name,Field{id,false}).first;
            }
            auto& field=it->second;
            if(!field.declared){
                if(added.size()>240000){flags|=AttributeCap;continue;}
                append(added,"["+num(field.id)+","+quote(name)+"]");field.declared=true;
            }
            if(v.type==String&&text(ctx,uint16_t(v.bits)).status!=1)flags|=AttributeString;
            now.push_back({field.id,v});
        }
        p.rows.clear();p.failure=0;
        std::sort(now.begin(),now.end());
        auto end=std::unique(now.begin(),now.end(),[](const Row& a,const Row& b){return a.id==b.id;});
        if(end!=now.end()){flags|=AttributeProtocol;now.erase(end,now.end());}
        // A partial scan is a standalone snapshot of the observed fields.
        // Never carry an unread field across a gap, or synthesize a deletion.
        bool baseline=reset||flags;
        size_t j=0,n=0,accepted=0;
        for(const auto& row:now){
            if(delta.size()>470000){flags|=AttributeCap;break;}
            if(!baseline){
                while(j<prior.size()&&prior[j].id<row.id){append(delta,"["+num(prior[j++].id)+"]");++n;}
                if(j<prior.size()&&prior[j].id==row.id && row.same(prior[j++])){++accepted;continue;}
            }
            append(delta,record(ctx,row,flags));++n;++accepted;
        }
        if(!baseline)while(j<prior.size()){append(delta,"["+num(prior[j++].id)+"]");++n;}
        if(accepted<now.size()&&!baseline){
            // An oversized delta cannot be committed as a complete history.
            delta.clear();accepted=0;baseline=true;
        }
        if(!flags){row_count+=now.size();old[key]=std::move(now);}
        else old.erase(key);
        ++sampled;if(flags)++partial;changes+=n;
        std::string s="{\"count\":"+num(accepted);
        if(flags)s+=",\"flags\":"+num(flags);
        if(baseline)s+=",\"reset\":true";
        if(!added.empty())s+=",\"names\":["+added+"]";
        if(!delta.empty())s+=",\"changes\":["+delta+"]";
        return s+"}";
    }
    std::string stats()const {
        return ",\"attribute_samples\":"+num(sampled)+",\"attribute_partial\":"+num(partial)+
            ",\"attribute_fields\":"+num(fields.size())+",\"attribute_changes\":"+num(changes);
    }
};
}

